//! Bounded AR2413 DMA engine control. A disabled TX queue can still
//! have frames pending. Engine idle does not prove that device writes
//! already accepted by the bridge or host have completed.
use crate::registers::RegisterIo;
const AR5K_CR: usize = 0x0008;
const AR5K_CR_RXE: u32 = 0x0000_0004;
const AR5K_CR_RXD: u32 = 0x0000_0020;
const AR5K_QCU_TXE: usize = 0x0840;
const AR5K_QCU_TXD: usize = 0x0880;
const AR5K_QUEUE_TXDP_0: usize = 0x0800;
// AR5212-family QCU status registers, one dword per queue.
const AR5K_QCU_STS_BASE: usize = 0x0a00;
const AR5K_QCU_STS_FRMPENDCNT: u32 = 0x3;
const TX_QUEUE_COUNT: usize = 10;
const TX_QUEUE_MASK: u32 = (1 << TX_QUEUE_COUNT) - 1;
const TX_QUEUE_0: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StopError {
    Absent,
    Timeout,
    Timer,
    UnexpectedQueue,
    DisableHeld,
}

fn read_valid(io: &mut impl RegisterIo, reg: usize) -> Result<u32, StopError> {
    match io.read(reg) {
        u32::MAX => Err(StopError::Absent),
        v => Ok(v),
    }
}

fn wait_clear(io: &mut impl RegisterIo, reg: usize, mask: u32, limit: u32) -> Result<(), StopError> {
    for _ in 0..limit {
        if read_valid(io, reg)? & mask == 0 {
            return Ok(());
        }
        if !io.delay_ms(1) {
            return Err(StopError::Timer);
        }
    }
    Err(StopError::Timeout)
}

pub fn stop_rx(io: &mut impl RegisterIo) -> Result<(), StopError> {
    read_valid(io, AR5K_CR)?;
    io.write(AR5K_CR, AR5K_CR_RXD);
    wait_clear(io, AR5K_CR, AR5K_CR_RXE, 50)
}

fn queue0_only(bits: u32) -> Result<(), StopError> {
    if bits & (TX_QUEUE_MASK & !TX_QUEUE_0) != 0 {
        Err(StopError::UnexpectedQueue)
    } else {
        Ok(())
    }
}

fn wait_tx_empty(io: &mut impl RegisterIo, limit: u32) -> Result<(), StopError> {
    for _ in 0..limit {
        let enabled = read_valid(io, AR5K_QCU_TXE)?;
        queue0_only(enabled)?;
        if enabled & TX_QUEUE_0 == 0 {
            let pending = read_valid(io, AR5K_QCU_STS_BASE)? & AR5K_QCU_STS_FRMPENDCNT;
            for q in 1..TX_QUEUE_COUNT {
                let status = read_valid(io, AR5K_QCU_STS_BASE + 4 * q)?;
                if status & AR5K_QCU_STS_FRMPENDCNT != 0 {
                    return Err(StopError::UnexpectedQueue);
                }
            }
            // Require the enable bits to still be clear after the status scan.
            let enabled_after = read_valid(io, AR5K_QCU_TXE)?;
            queue0_only(enabled_after)?;
            if pending == 0 && enabled_after & TX_QUEUE_0 == 0 {
                return Ok(());
            }
        }
        if !io.delay_ms(1) {
            return Err(StopError::Timer);
        }
    }
    Err(StopError::Timeout)
}

/// Fast hot-path check for QCU 0 only (avoids polling all 10 QCU status regs per TX).
pub fn wait_tx_q0_idle(io: &mut impl RegisterIo) -> Result<(), StopError> {
    for _ in 0..10 {
        let enabled = read_valid(io, AR5K_QCU_TXE)?;
        if enabled & TX_QUEUE_0 == 0 {
            let pending = read_valid(io, AR5K_QCU_STS_BASE)? & AR5K_QCU_STS_FRMPENDCNT;
            if pending == 0 {
                return Ok(());
            }
        }
        if !io.delay_ms(1) {
            return Err(StopError::Timer);
        }
    }
    Err(StopError::Timeout)
}

/// Before replacing a descriptor or reusing its buffer, also refuse a
/// disable request retained by an earlier failed stop. Retry stop explicitly.
pub fn wait_tx_idle(io: &mut impl RegisterIo) -> Result<(), StopError> {
    let disabled = read_valid(io, AR5K_QCU_TXD)?;
    queue0_only(disabled)?;
    if disabled & TX_QUEUE_0 != 0 {
        return Err(StopError::DisableHeld);
    }
    wait_tx_empty(io, 10)
}

pub fn stop_tx(io: &mut impl RegisterIo) -> Result<(), StopError> {
    // Ferric only owns Q0. Do not overwrite another queue's disable bits.
    queue0_only(read_valid(io, AR5K_QCU_TXE)?)?;
    queue0_only(read_valid(io, AR5K_QCU_TXD)?)?;
    io.write(AR5K_QCU_TXD, TX_QUEUE_0);
    wait_tx_empty(io, 20)?;
    io.write(AR5K_QUEUE_TXDP_0, 0);
    io.write(AR5K_QCU_TXD, 0);
    Ok(())
}

pub fn stop_all(io: &mut impl RegisterIo) -> Result<(), StopError> {
    let rx = stop_rx(io);
    let tx = stop_tx(io);
    rx.and(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINAL_PTR: u32 = 0x12340;
    struct Mock {
        rx: u32,
        tx: u32,
        statuses: [u32; TX_QUEUE_COUNT],
        ptr: u32,
        rx_ptr: u32,
        disabled: u32,
        stuck_rx: bool,
        stuck_tx: bool,
        delay_ok: bool,
        empty_after_ms: Option<u32>,
        reenable_on_last_status: bool,
        elapsed: u32,
        tx_writes: u32,
    }

    impl RegisterIo for Mock {
        fn read(&mut self, o: usize) -> u32 {
            match o {
                AR5K_CR => self.rx,
                0x0c => self.rx_ptr,
                AR5K_QCU_TXE => self.tx,
                AR5K_QCU_TXD => self.disabled,
                o if (AR5K_QCU_STS_BASE..AR5K_QCU_STS_BASE + TX_QUEUE_COUNT * 4).contains(&o) => {
                    let q = (o - AR5K_QCU_STS_BASE) / 4;
                    if q == TX_QUEUE_COUNT - 1 && self.reenable_on_last_status {
                        self.tx = TX_QUEUE_0;
                    }
                    self.statuses[q]
                }
                _ => panic!("unexpected MMIO read {o:x}"),
            }
        }

        fn write(&mut self, o: usize, v: u32) {
            match o {
                AR5K_CR => {
                    if v == AR5K_CR_RXE {self.rx=v;}
                    else {
                        assert_eq!(v, AR5K_CR_RXD);
                        if !self.stuck_rx {self.rx=0;}
                    }
                }
                AR5K_QCU_TXD => {
                    self.tx_writes += 1;
                    self.disabled = v;
                    if v == TX_QUEUE_0 && !self.stuck_tx {
                        self.tx &= !TX_QUEUE_0;
                    }
                }
                AR5K_QUEUE_TXDP_0 => {
                    self.tx_writes += 1;
                    assert_eq!(self.tx, 0);
                    assert!(self.statuses.iter().all(|v| v & AR5K_QCU_STS_FRMPENDCNT == 0));
                    assert_eq!(self.disabled, TX_QUEUE_0);
                    self.ptr = v;
                }
                _ => panic!("unexpected MMIO write {o:x}"),
            }
        }

        fn delay_ms(&mut self, ms: u32) -> bool {
            if !self.delay_ok {
                return false;
            }
            self.elapsed += ms;
            if self.empty_after_ms == Some(self.elapsed) {
                self.statuses[0] = 0;
            }
            true
        }
    }

    fn fixture() -> Mock {
        Mock {
            rx: AR5K_CR_RXE,
            tx: TX_QUEUE_0,
            statuses: [0; TX_QUEUE_COUNT],
            ptr: ORIGINAL_PTR,
            rx_ptr: 0,
            disabled: 0,
            stuck_rx: false,
            stuck_tx: false,
            delay_ok: true,
            empty_after_ms: None,
            reenable_on_last_status: false,
            elapsed: 0,
            tx_writes: 0,
        }
    }

    #[test]
    fn retained_rx_resume_accepts_only_an_aligned_owned_rx_pointer(){
        let r=crate::dma::Region::new(0x20000,0x40000).unwrap();
        let mut m=fixture();
        m.rx=0;
        for ptr in [0,0x3ffc0,0x40004,0x40200,u32::MAX]{
            m.rx_ptr=ptr;
            assert!(!resume_retained_rx(&mut m,r));
            assert_eq!((m.rx,m.rx_ptr),(0,ptr));
        }
        m.rx_ptr=0x40040;
        assert!(resume_retained_rx(&mut m,r));
        assert_eq!((m.rx,m.rx_ptr),(AR5K_CR_RXE,0x40040));
        assert!(!resume_retained_rx(&mut m,r));
    }

    #[test]
    fn stop_both() {
        let mut m = fixture();
        // Other QCU status fields are not the pending count.
        m.statuses[0] = 0x0000_ff00;
        assert_eq!(stop_all(&mut m), Ok(()));
        assert_eq!((m.rx, m.tx, m.ptr, m.disabled), (0, 0, 0, 0));
    }

    #[test]
    fn stuck_queue_keeps_descriptor() {
        let mut m = fixture();
        m.stuck_tx = true;
        assert_eq!(stop_tx(&mut m), Err(StopError::Timeout));
        assert_eq!((m.ptr, m.disabled), (ORIGINAL_PTR, TX_QUEUE_0));
    }

    #[test]
    fn disabled_with_pending_retains_descriptor_and_inhibits_reuse() {
        let mut m = fixture();
        m.statuses[0] = 1;
        assert_eq!(stop_tx(&mut m), Err(StopError::Timeout));
        assert_eq!((m.tx, m.ptr, m.disabled), (0, ORIGINAL_PTR, TX_QUEUE_0));
        assert_eq!(m.tx_writes, 1);
        m.statuses[0] = 0;
        assert_eq!(wait_tx_idle(&mut m), Err(StopError::DisableHeld));
        assert_eq!(stop_tx(&mut m), Ok(()));
        assert_eq!(wait_tx_idle(&mut m), Ok(()));
    }

    #[test]
    fn delayed_empty_is_observed_before_releasing_descriptor() {
        let mut m = fixture();
        m.statuses[0] = 2;
        m.empty_after_ms = Some(3);
        assert_eq!(stop_tx(&mut m), Ok(()));
        assert_eq!((m.elapsed, m.ptr, m.disabled), (3, 0, 0));
    }

    #[test]
    fn unexpected_queue_is_never_disarmed_or_cleared() {
        for q in 1..TX_QUEUE_COUNT {
            let mut m = fixture();
            m.tx |= 1 << q;
            assert_eq!(stop_tx(&mut m), Err(StopError::UnexpectedQueue));
            assert_eq!(m.tx_writes, 0);

            let mut m = fixture();
            m.disabled = 1 << q;
            assert_eq!(stop_tx(&mut m), Err(StopError::UnexpectedQueue));
            assert_eq!((m.tx_writes, m.disabled), (0, 1 << q));

            let mut m = fixture();
            m.statuses[q] = 1;
            assert_eq!(stop_tx(&mut m), Err(StopError::UnexpectedQueue));
            assert_eq!((m.ptr, m.tx_writes), (ORIGINAL_PTR, 1));
        }
    }

    #[test]
    fn queue_that_reenables_during_status_scan_is_not_idle() {
        let mut m = fixture();
        m.reenable_on_last_status = true;
        assert_eq!(stop_tx(&mut m), Err(StopError::Timeout));
        assert_eq!((m.ptr, m.disabled), (ORIGINAL_PTR, TX_QUEUE_0));
    }

    #[test]
    fn absent_and_timer() {
        for q in 0..TX_QUEUE_COUNT {
            let mut m = fixture();
            m.statuses[q] = u32::MAX;
            assert_eq!(stop_tx(&mut m), Err(StopError::Absent));
            assert_eq!((m.ptr, m.disabled), (ORIGINAL_PTR, TX_QUEUE_0));
        }
        let mut m = fixture();
        m.tx = u32::MAX;
        assert_eq!(stop_tx(&mut m), Err(StopError::Absent));
        m.tx = TX_QUEUE_0;
        m.statuses[0] = 1;
        m.delay_ok = false;
        assert_eq!(stop_tx(&mut m), Err(StopError::Timer));
        assert_eq!((m.ptr, m.disabled), (ORIGINAL_PTR, TX_QUEUE_0));
    }

    #[test]
    fn stuck_rx_prevents_combined_success_even_with_idle_tx() {
        let mut m = fixture();
        m.stuck_rx = true;
        assert_eq!(stop_all(&mut m), Err(StopError::Timeout));
        assert_eq!((m.rx, m.tx), (AR5K_CR_RXE, 0));
    }
}

/// Disable interrupt generation and verify the global mask.
pub fn mask_irqs(io:&mut impl RegisterIo)->bool{
    if io.read(0x24)==u32::MAX{return false;}
    io.write(0x24,0);io.write(0xa0,0);
    io.read(0x24)==0 && io.read(0xa0)==0
}
/// Enable or disable AR2413 RXOK hardware interrupts (matches gate1-svc).
pub fn set_irq_rx(io:&mut impl RegisterIo,enable:bool){
    io.write(0x24,0);
    let _=io.read(0x24);
    let _=io.read(0xc0);
    io.write(0x80,u32::MAX);
    let _=io.read(0x80);
    if enable {
        io.write(0xa0,1);
        io.write(0x24,1);
        let _=io.read(0x24);
    } else {
        io.write(0xa0,0);
        let _=io.read(0xa0);
    }
}
/// Acknowledge AR2413 interrupts on shared level-triggered PCI IRQ 11.
/// Returns non-zero PISR bits if the card owned the interrupt, 0 otherwise.
pub fn ack_irq(io:&mut impl RegisterIo)->u32{
    let pend=io.read(0x4008);
    if pend==u32::MAX||(pend&1)==0{return 0;}
    let pisr=io.read(0xc0);
    if pisr==u32::MAX{return 0;}
    if pisr!=0{
        io.write(0x80,pisr);
        let _=io.read(0x80);
    }
    pisr
}
/// If RX DMA halted (e.g. RXORN/RXEOL), re-arm RXDP + RXE cleanly.
pub fn rearm_rx_if_halted(io:&mut impl RegisterIo,physical:u32)->bool{
    let cr=io.read(AR5K_CR);
    if cr==u32::MAX||(cr&AR5K_CR_RXE)!=0{return false;}
    if physical==0||physical&15!=0{return false;}
    io.write(0x0c,physical);
    io.write(AR5K_CR,AR5K_CR_RXE);
    let _=io.read(AR5K_CR);
    true
}
/// Resume RX at the existing hardware pointer inside a retained ring.
/// This is not a DMA drain witness; neither RXDP nor the ring is rewritten.
pub fn resume_retained_rx(io:&mut impl RegisterIo, region:crate::dma::Region)->bool {
    let cr=io.read(AR5K_CR);
    if cr==u32::MAX||cr&AR5K_CR_RXE!=0||!retained_rx_pointer(io,region){return false;}
    io.write(AR5K_CR,AR5K_CR_RXE);
    retained_rx_running(io,region)
}

fn retained_rx_pointer(io:&mut impl RegisterIo,region:crate::dma::Region)->bool{
    use crate::dma::{RX_DESC_COUNT,RX_DESC_STRIDE};
    io.read(0x0c).checked_sub(region.physical).is_some_and(|offset|
        (offset as usize)<RX_DESC_COUNT*RX_DESC_STRIDE && (offset as usize)%RX_DESC_STRIDE==0)
}

/// Read-only check for scan-to-handshake receive. It does not establish drain.
pub fn retained_rx_running(io:&mut impl RegisterIo,region:crate::dma::Region)->bool{
    let live=io.read(AR5K_CR);
    live!=u32::MAX&&live&AR5K_CR_RXE!=0&&retained_rx_pointer(io,region)
}

/// Start RX only with a prepared ring and an active DMA lease.
pub fn start_rx(io:&mut impl RegisterIo,physical:u32)->bool{
    if physical==0||physical&15!=0||io.read(AR5K_CR)==u32::MAX{return false;}
    io.write(0x0c,physical);
    if io.read(0x0c)!=physical{return false;}
    io.write(AR5K_CR,AR5K_CR_RXE);
    let v=io.read(AR5K_CR);v!=u32::MAX&&v&AR5K_CR_RXE!=0
}
