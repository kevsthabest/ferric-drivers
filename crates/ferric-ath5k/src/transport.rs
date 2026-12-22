//! Polled AR2413 management/data transport. Caller owns the DMA lease.
//! Reuse a submitted TX descriptor only after both DONE and QCU idle.
use crate::{registers::RegisterIo,engine,scan::ScanIo,dma::{Region,TX_DESC_OFF,TX_BUF_OFF,WIFI_DMA_SIZE,RX_DESC_COUNT,RX_DESC_STRIDE,RX_BUF_BASE,RX_BUF_SIZE},build_5212_tx_ctl,decode_5212_rx_status,encode_ccmp_key_words,connection::{AuthTx,LinkIo,Error}};
const AR5K_STA_ID1: usize = 0x8004;
const AR5K_STA_ID1_AP: u32 = 0x0001_0000;
const AR5K_STA_ID1_ADHOC: u32 = 0x0002_0000;
const AR5K_STA_ID1_PWR_SV: u32 = 0x0004_0000;
const AR5K_STA_ID1_NO_KEYSRCH: u32 = 0x0008_0000;
const AR5K_STA_ID1_DEFAULT_ANTENNA: u32 = 0x0020_0000;
const AR5K_STA_ID1_DESC_ANTENNA: u32 = 0x0040_0000;
const AR5K_STA_ID1_RTS_DEF_ANTENNA: u32 = 0x0080_0000;
const AR5K_STA_ID1_SELFGEN_DEF_ANT: u32 = 0x0400_0000;
const AR5K_STA_ID1_KEYSRCH_MODE: u32 = 0x1000_0000;
const AR5K_STA_ID1_BASE_RATE_11B: u32 = 0x0200_0000;
const AR5K_STA_ID1_ACKCTS_6MB: u32 = 0x0100_0000;
const AR5K_PHY_FAST_ANT_DIV: usize = 0xA208;
const AR5K_PHY_FAST_ANT_DIV_EN: u32 = 0x0000_2000;
const AR5K_PHY_AGCCTL: usize = 0x9860;
const AR5K_PHY_AGCCTL_OFDM_DIV_DIS: u32 = 0x0000_0008;
const AR5K_DEFAULT_ANTENNA: usize = 0x8058;
const AR5K_STA_ID0: usize = 0x8000;
const AR5K_BSSMSKL: usize = 0x80E0;
const AR5K_BSSMSKU: usize = 0x80E4;
const AR5K_BSS_ID0: usize = 0x8008;
const AR5K_BSS_ID1: usize = 0x800C;
const AR5K_BSS_ID1_AID_S: u32 = 16;
const AR5K_DIAG_SW_5211: usize = 0x8048;
const AR5K_DIAG_SW_DIS_ENC: u32 = 0x0000_0008;
const AR5K_DIAG_SW_DIS_DEC: u32 = 0x0000_0010;
const AR5K_KEYTABLE_SIZE: usize = 128;
const AR5K_KEYTABLE_0: usize = 0x8800;
const AR5K_SREV: usize = 0x4020;
const AR5K_KEYTABLE_TYPE_CLR: u32 = 0x0000_0007;
const AR5K_TXCFG: usize = 0x0030;
const AR5K_TXCFG_SDMAMR: u32 = 0x0000_0007;
const AR5K_TXCFG_TXFULL: u32 = 0x0000_03F0;
const AR5K_TXCFG_SDMAMR_128B: u32 = 0x0000_0005;
const AR5K_TXCFG_TXFULL_64B: u32 = 0x0000_0010;
const AR5K_DCU_LCL_IFS_0: usize = 0x1040;
const AR5K_DCU_RETRY_LMT_0: usize = 0x1080;
const AR5K_QCU_MISC_0: usize = 0x09C0;
const AR5K_DCU_MISC_0: usize = 0x1100;
const AR5K_DCU_MISC_FRAG_WAIT: u32 = 0x0000_0100;
const AR5K_DCU_QCUMASK_0: usize = 0x1000;
const AR5K_QUEUE_TXDP_0: usize = 0x0800;
const TX_DATA: usize = TX_DESC_OFF + 4;
const TX_STATUS0: usize = TX_DESC_OFF + 24;
const TX_STATUS1: usize = TX_DESC_OFF + 28;
const TX_DONE: u32 = 1;
const TX_OK: u32 = 1;

fn tx_completed(status: u32) -> bool {
    status != u32::MAX && status & TX_DONE != 0
}
pub fn ar2413_set_sta_bssid(
    io: &mut impl RegisterIo,
    sta_mac: &[u8; 6],
    bssid: &[u8; 6],
    aid: u16,
) {
    let sta_lo = u32::from_le_bytes([sta_mac[0], sta_mac[1], sta_mac[2], sta_mac[3]]);
    let sta_hi = u16::from_le_bytes([sta_mac[4], sta_mac[5]]) as u32;
    let bss_lo = u32::from_le_bytes([bssid[0], bssid[1], bssid[2], bssid[3]]);
    let bss_hi = u16::from_le_bytes([bssid[4], bssid[5]]) as u32;

    {
        let mut pcu_reg = io.read(AR5K_STA_ID1) & 0xFFFF_0000;
        pcu_reg &= !(AR5K_STA_ID1_AP
            | AR5K_STA_ID1_ADHOC
            | AR5K_STA_ID1_PWR_SV
            | AR5K_STA_ID1_NO_KEYSRCH
            | AR5K_STA_ID1_DEFAULT_ANTENNA
            | AR5K_STA_ID1_DESC_ANTENNA
            | AR5K_STA_ID1_RTS_DEF_ANTENNA
            | AR5K_STA_ID1_SELFGEN_DEF_ANT);
        // Use Linux ath5k AR5K_ANTMODE_DEFAULT (phy.c:2310-2317) now that the
        // PCB's EEPROM RF antenna switch tables (0x9960/0x9964) are programmed.
        pcu_reg |= AR5K_STA_ID1_KEYSRCH_MODE
            | AR5K_STA_ID1_BASE_RATE_11B
            | AR5K_STA_ID1_ACKCTS_6MB;

        let fast_div = io.read(AR5K_PHY_FAST_ANT_DIV);
        io.write(AR5K_PHY_FAST_ANT_DIV, fast_div | AR5K_PHY_FAST_ANT_DIV_EN);
        let agc = io.read(AR5K_PHY_AGCCTL);
        io.write(AR5K_PHY_AGCCTL, agc & !AR5K_PHY_AGCCTL_OFDM_DIV_DIS);
        io.write(AR5K_DEFAULT_ANTENNA, 1);

        io.write(AR5K_STA_ID0, sta_lo);
        io.write(AR5K_STA_ID1, pcu_reg | sta_hi);

        // Match all 48 bits of our STA MAC for hardware ACK generation.
        io.write(AR5K_BSSMSKL, 0xFFFF_FFFF);
        io.write(AR5K_BSSMSKU, 0x0000_FFFF);

        io.write(AR5K_BSS_ID0, bss_lo);
        io.write(AR5K_BSS_ID1,
            bss_hi | (((aid as u32) & 0x3FFF) << AR5K_BSS_ID1_AID_S),
        );

        // Ensure hardware encryption/decryption engines are enabled.
        let diag = io.read(AR5K_DIAG_SW_5211);
        io.write(AR5K_DIAG_SW_5211,
            diag & !(AR5K_DIAG_SW_DIS_ENC | AR5K_DIAG_SW_DIS_DEC),
        );
    }
}


pub fn ar2413_install_ccmp_key(
    io: &mut impl RegisterIo,
    slot: u8,
    key: &[u8; 16],
    mac: Option<&[u8; 6]>,
) {
    if (slot as usize) >= AR5K_KEYTABLE_SIZE {
        return;
    }
    let words = encode_ccmp_key_words(key, mac);
    let off = AR5K_KEYTABLE_0 + (slot as usize) * 32;
    let mut i = 0usize;
    while i < 8 {
        { io.write(off + i * 4, words[i]) };
        i += 1;
    }
    let _ = { io.read(AR5K_SREV) };
}


pub fn ar2413_clear_keycache(io: &mut impl RegisterIo) {
    for slot in 0..AR5K_KEYTABLE_SIZE {
        let off = AR5K_KEYTABLE_0 + slot * 32;
        {
            io.write(off + 0, 0);
            io.write(off + 4, 0);
            io.write(off + 8, 0);
            io.write(off + 12, 0);
            io.write(off + 16, 0);
            io.write(off + 20, AR5K_KEYTABLE_TYPE_CLR);
            io.write(off + 24, 0);
            io.write(off + 28, 0);
        }
    }
}


pub fn ar2413_init_tx_q0(io: &mut impl RegisterIo) -> bool {
    {
        if engine::stop_tx(io).is_err(){return false;}
        // Configure TX DMA burst = 128B and FIFO trigger level = 64B (dma.c:857-858).
        let txcfg = io.read(AR5K_TXCFG);
        io.write(AR5K_TXCFG,
            (txcfg & !(AR5K_TXCFG_SDMAMR | AR5K_TXCFG_TXFULL))
                | AR5K_TXCFG_SDMAMR_128B
                | AR5K_TXCFG_TXFULL_64B,
        );

        // DCU 0 local IFS: cw_min=15, cw_max=1023, aifs=2 (qcu.c:340-344).
        let lcl_ifs = 15u32 | (1023u32 << 10) | (2u32 << 20);
        io.write(AR5K_DCU_LCL_IFS_0, lcl_ifs);

        // DCU 0 retry limits: rts=4, sta_rts=4, sta_data=14 (covers 4-stage MRR ladder).
        let retry_lmt = 4u32 | (4u32 << 8) | (14u32 << 14);
        io.write(AR5K_DCU_RETRY_LMT_0, retry_lmt);

        // QCU 0 misc: ASAP scheduling; DCU 0 misc: wait for next fragment (qcu.c:357-358).
        io.write(AR5K_QCU_MISC_0, 0);
        io.write(AR5K_DCU_MISC_0, AR5K_DCU_MISC_FRAG_WAIT);

        // Map QCU 0 -> DCU 0 (qcu.c:539) and clear TXDP(0).
        io.write(AR5K_DCU_QCUMASK_0, 1);
        io.write(AR5K_QUEUE_TXDP_0, 0);
    }
    true
}

/// Experimental raw receive mode. Verify the pinned endpoint and readback;
/// this is not a proof that silicon preserves ciphertext and its MIC.
pub fn enable_raw_rx(io:&mut impl RegisterIo,srev:u32)->bool{
    if srev==0||srev==u32::MAX||io.read(AR5K_SREV)!=srev{return false;}
    let diag=io.read(AR5K_DIAG_SW_5211);
    if diag==u32::MAX{return false;}
    io.write(AR5K_DIAG_SW_5211,diag|AR5K_DIAG_SW_DIS_DEC);
    io.read(AR5K_DIAG_SW_5211)==diag|AR5K_DIAG_SW_DIS_DEC&&io.read(AR5K_SREV)==srev
}

/// Update only the AID on the currently selected AP, without tuning or reset.
pub fn set_retained_aid(io:&mut impl RegisterIo,ap:&[u8;6],aid:u16)->bool{
    if aid>2007{return false;}
    let low=u32::from_le_bytes([ap[0],ap[1],ap[2],ap[3]]);
    let high=u32::from(u16::from_le_bytes([ap[4],ap[5]]));
    let current=io.read(AR5K_BSS_ID1);
    if current==u32::MAX||io.read(AR5K_BSS_ID0)!=low||current&0xffff!=high{return false;}
    let value=high|(u32::from(aid)<<AR5K_BSS_ID1_AID_S);
    io.write(AR5K_BSS_ID1,value);
    io.read(AR5K_BSS_ID1)==value
}

/// Change only the peer address of an already parked slot. The caller
/// validated the owned region, retired TX, and cleared the previous keys.
pub fn retarget_parked_bssid(io:&mut impl RegisterIo, old:&[u8;6], new:&[u8;6], srev:u32)->bool{
    if srev==0 || srev==u32::MAX || old==new || *new==[0;6] || new[0]&1!=0 {return false;}
    let low=|a:&[u8;6]|u32::from_le_bytes([a[0],a[1],a[2],a[3]]);
    let high=|a:&[u8;6]|u32::from(u16::from_le_bytes([a[4],a[5]]));
    if io.read(AR5K_SREV)!=srev || io.read(AR5K_BSS_ID0)!=low(old)
        || io.read(AR5K_BSS_ID1)!=high(old){return false;}
    io.write(AR5K_BSS_ID0,low(new));
    io.write(AR5K_BSS_ID1,high(new)); // AID remains zero until association
    io.read(AR5K_SREV)==srev && io.read(AR5K_BSS_ID0)==low(new)
        && io.read(AR5K_BSS_ID1)==high(new)
}

/// Prove the TX slot can be touched without assuming that idle QCU implies
/// completion. Does not write the slot or touch RX.
pub fn tx_slot_retired(io: &mut impl ScanIo, region: Region) -> bool {
    if engine::wait_tx_idle(io).is_err() {
        return false;
    }
    let previous = io.dma_read(TX_DATA);
    previous == 0 || (previous == region.physical + TX_BUF_OFF as u32
        && tx_completed(io.dma_read(TX_STATUS1)))
}

fn tx_slot_retired_fast(io: &mut impl ScanIo, region: Region) -> bool {
    if engine::wait_tx_q0_idle(io).is_err() {
        return false;
    }
    let previous = io.dma_read(TX_DATA);
    previous == 0 || (previous == region.physical + TX_BUF_OFF as u32
        && tx_completed(io.dma_read(TX_STATUS1)))
}

/// Remove the old association's hardware keys without stopping/rearming RX
/// or clearing descriptors. Verified only by the key slot control readbacks,
/// not by a read of secret key bytes or as a DMA drain.
pub fn park_association(io: &mut impl ScanIo, region: Region, srev: u32) -> bool {
    if srev == 0 || srev == u32::MAX || io.read(AR5K_SREV) != srev
        || !tx_slot_retired(io, region) || io.read(AR5K_SREV) != srev {
        return false;
    }
    // The standalone supplicant owns group slots 1..=3 and pairwise slot 4.
    for slot in 1..=4 {
        let o = AR5K_KEYTABLE_0 + slot * 32;
        io.write(o + 28, 0); // invalidate the old MAC/key match first
        io.write(o + 20, AR5K_KEYTABLE_TYPE_CLR);
        for word in [0, 4, 8, 12, 16, 24] {
            io.write(o + word, 0);
        }
    }
    let bssid = io.read(AR5K_BSS_ID1);
    if bssid == u32::MAX { return false; }
    io.write(AR5K_BSS_ID1, bssid & 0xffff); // keep the existing AP filter, drop AID
    io.read(AR5K_SREV) == srev
        && io.read(AR5K_BSS_ID1) == bssid & 0xffff
        && (1..=4).all(|slot| {
            let o = AR5K_KEYTABLE_0 + slot * 32;
            io.read(o + 20) == AR5K_KEYTABLE_TYPE_CLR && io.read(o + 28) == 0
        })
}

pub trait TransportIo:ScanIo{
    fn copy_tx(&mut self,offset:usize,src:&[u8])->bool;
    fn observe_tx(&mut self,_status:AuthTx,_raw:Option<u32>){}
    fn observe_rx(&mut self,_status:u32){}
    fn observe_rx_poll(&mut self){}
}
pub struct Transport<'a,T:TransportIo>{
    pub io:&'a mut T,pub region:Region,pub sta:[u8;6],pub ap:[u8;6],pub rx_index:usize,
}
impl<T:TransportIo> Transport<'_,T>{
    pub fn transmit(&mut self,frame:&[u8],rate:u8)->bool{
        self.transmit_result(frame,rate).0==AuthTx::DoneOk
    }
    /// Same TX path and observation callback; retain the classified result
    /// for a provider that needs it instead of collapsing it to a boolean.
    pub fn transmit_report(&mut self, frame: &[u8], rate: u8) -> (AuthTx, Option<u32>) {
        self.transmit_result(frame, rate)
    }
    fn transmit_result(&mut self,frame:&[u8],rate:u8)->(AuthTx,Option<u32>){
        let result=self.transmit_inner(frame,rate);
        self.io.observe_tx(result.0,result.1);
        result
    }
    fn transmit_inner(&mut self,frame:&[u8],rate:u8)->(AuthTx,Option<u32>){
        if frame.is_empty()||frame.len()>WIFI_DMA_SIZE-TX_BUF_OFF||rate&31==0{return (AuthTx::NotSubmitted,None);}
        if !tx_slot_retired_fast(self.io, self.region) { return (AuthTx::NotSubmitted,None); }
        let data = self.region.physical + TX_BUF_OFF as u32;
        if !self.io.copy_tx(TX_BUF_OFF,frame){return (AuthTx::NotSubmitted,None);}
        let ctl=build_5212_tx_ctl(frame.len(),rate,None,false);
        let words=[0,data,ctl.ctl0,ctl.ctl1,ctl.ctl2,ctl.ctl3,0,0];
        for (i,v) in words.into_iter().enumerate(){self.io.dma_write(TX_DESC_OFF+i*4,v);}
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
        self.io.write(AR5K_QUEUE_TXDP_0,self.region.physical+TX_DESC_OFF as u32);
        self.io.write(0x0840,1);
        let _=self.io.read(0x0840);
        // Spin briefly (~500 us) so fast 36M/18M OFDM frames return without sleeping 1 ms,
        // then fall back to 1 ms polling capped at 15 ms so a lost ACK cannot starve
        // concurrent audio periods (e.g. VSBHDA 10.67 ms IRQ 11) under Ring-0 CLI.
        for iter in 0..515u32{
            if tx_completed(self.io.dma_read(TX_STATUS1)) {
                let status = self.io.dma_read(TX_STATUS0);
                return if status==u32::MAX{(AuthTx::BadStatus,None)}
                    else if status&TX_OK!=0{(AuthTx::DoneOk,None)}
                    else{(AuthTx::DoneNotOk,Some(status))};
            }
            if iter<500{self.io.spin_us_hint();}
            else if !self.io.delay_ms(1){break;}
        }
        if engine::stop_tx(self.io).is_ok(){
            // QCU 0 is confirmed idle and TXDP_0 is zeroed; retire the timed-out
            // slot so later transmissions and disconnect recover cleanly.
            self.io.dma_write(TX_DATA,0);
        }
        (AuthTx::NoDone,None)
    }
    pub fn receive_raw(&mut self,out:&mut [u8],ms:u32)->Result<Option<usize>,Error>{
        self.receive_with_rearm(out,ms,true)
    }
    /// Poll and recycle completed descriptors, without rewriting RXDP.
    pub fn receive_retained(&mut self,out:&mut [u8])->Result<Option<usize>,Error>{
        self.receive_with_rearm(out,0,false)
    }
    /// Management receive after a passive sweep. Preserve the existing
    /// DMA cursor even if the hardware halts; unlike ordinary receive this
    /// must not call the generic RXDP re-arm helper.
    pub fn receive_swept_handshake(&mut self,out:&mut [u8],ms:u32)->Result<Option<usize>,Error>{
        let rounds=ms.clamp(1,100);
        for round in 0..rounds {
            if !engine::retained_rx_running(self.io,self.region){return Err(Error::Transport);}
            if let Some(n)=self.receive_retained(out)?{return Ok(Some(n-4));}
            if round+1<rounds&&!self.io.delay_ms(1){return Err(Error::Transport);}
        }
        Ok(None)
    }
    fn receive_with_rearm(&mut self,out:&mut [u8],ms:u32,rearm:bool)->Result<Option<usize>,Error>{
        self.io.observe_rx_poll();
        let rounds=if ms==0{1}else{ms.min(100)};
        for round in 0..rounds{
            let start=self.rx_index;
            let mut found_any=false;
            for step in 0..RX_DESC_COUNT{
                let idx=(start+step)%RX_DESC_COUNT;let o=idx*RX_DESC_STRIDE;
                let s=self.io.dma_read(o+20);if s&1==0{continue;}
                found_any=true;
                self.io.observe_rx(s);
                let d=decode_5212_rx_status(self.io.dma_read(o+16),s);
                let len=usize::from(d.len);
                let valid=d.ok&&len>=4&&len<=RX_BUF_SIZE&&len<=out.len();
                let copied=valid&&self.io.copy_frame(RX_BUF_BASE+idx*RX_BUF_SIZE,&mut out[..len]);
                core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
                self.io.dma_write(o+12,RX_BUF_SIZE as u32);self.io.dma_write(o+16,0);self.io.dma_write(o+20,0);
                self.rx_index=(idx+1)%RX_DESC_COUNT;
                if valid&&!copied{return Err(Error::Transport);}
                if copied{return Ok(Some(len));}
            }
            if rearm&&!found_any{
                let cur_phys=self.region.physical+(self.rx_index*RX_DESC_STRIDE) as u32;
                let _=engine::rearm_rx_if_halted(self.io,cur_phys);
            }
            if ms>0&&round+1<rounds&&!self.io.delay_ms(1){return Err(Error::Transport);}
        }
        Ok(None)
    }
}
impl<T:TransportIo> LinkIo for Transport<'_,T>{
    fn send(&mut self,f:&[u8])->bool{self.transmit(f,0x1b)}
    fn send_auth(&mut self,f:&[u8])->(AuthTx,Option<u32>){self.transmit_result(f,0x1b)}
    fn receive(&mut self,dst:&mut [u8],ms:u32)->Result<Option<usize>,Error>{Ok(self.receive_raw(dst,ms)?.map(|n|n-4))}
    fn set_aid(&mut self,aid:u16)->bool{
        ar2413_set_sta_bssid(self.io,&self.sta,&self.ap,aid);
        self.io.read(AR5K_BSS_ID1)>>AR5K_BSS_ID1_AID_S==u32::from(aid)
    }
    fn install_keys(&mut self,tk:&[u8;16],gtk:&[u8;16],idx:u8)->bool{
        if !(1..=3).contains(&idx){return false;}
        let mut group=self.sta;group[0]|=1;
        ar2413_install_ccmp_key(self.io,4,tk,Some(&self.ap));
        ar2413_install_ccmp_key(self.io,idx,gtk,Some(&group));
        // Verify readable type/MAC fields without assuming key RAM is readable.
        for (slot,key,mac) in [(4,tk,self.ap),(idx,gtk,group)]{
            let words=encode_ccmp_key_words(key,Some(&mac));let o=AR5K_KEYTABLE_0+usize::from(slot)*32;
            if self.io.read(o+20)!=words[5]||self.io.read(o+24)!=words[6]||self.io.read(o+28)!=words[7]{return false;}
        }
        true
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn swept_handshake_refuses_halt_or_invalid_cursor_without_rearming(){
        struct Ring{cr:u32,dp:u32,delays:u32,halt_on_delay:bool}
        impl RegisterIo for Ring{
            fn read(&mut self,o:usize)->u32{match o{8=>self.cr,12=>self.dp,_=>panic!("unexpected read")}}
            fn write(&mut self,_:usize,_:u32){panic!("swept handshake wrote a register")}
            fn delay_ms(&mut self,_:u32)->bool{
                self.delays+=1;
                if self.halt_on_delay{self.cr=0;}
                true
            }
        }
        impl ScanIo for Ring {
            fn dma_read(&mut self,_:usize)->u32{0}
            fn dma_write(&mut self,_:usize,_:u32){panic!("no descriptor completed")}
            fn copy_frame(&mut self,_:usize,_:&mut [u8])->bool{panic!("no frame completed")}
        }
        impl TransportIo for Ring{
            fn copy_tx(&mut self,_:usize,_:&[u8])->bool{panic!("receive transmitted")}
        }
        let region=Region{linear:0x10000,physical:0x40000};
        for (cr,dp,halt,ok,delays) in [
            (4,region.physical,false,true,2),
            (4,region.physical,true,false,1),
            (0,region.physical,false,false,0),
            (u32::MAX,region.physical,false,false,0),
            (4,region.physical+1,false,false,0),
            (4,region.physical-16,false,false,0),
        ] {
            let mut io=Ring{cr,dp,delays:0,halt_on_delay:halt};
            let mut t=Transport{io:&mut io,region,sta:[2;6],ap:[4;6],rx_index:0};
            let mut frame=[0;RX_BUF_SIZE];
            let result=t.receive_swept_handshake(&mut frame,3);
            if ok{assert!(matches!(result,Ok(None)));}else{assert!(matches!(result,Err(Error::Transport)));}

            assert_eq!(io.delays,delays);
        }
    }
    struct Mock{dma:[u32;4096],busy:bool,pending:u32,tx_copy:u32,complete:bool,status0:u32,status0_reads:u32}
    impl RegisterIo for Mock{
        fn read(&mut self,o:usize)->u32{match o{0x0840 if self.busy=>1,0x0a00=>self.pending,_=>0}}
        fn write(&mut self,o:usize,v:u32){if o==0x840&&v==1&&self.complete{self.dma[TX_STATUS0/4]=self.status0;self.dma[(TX_DESC_OFF+28)/4]=1;}}
        fn delay_ms(&mut self,_:u32)->bool{true}
    }
    impl ScanIo for Mock{
        fn dma_read(&mut self,o:usize)->u32{if o==TX_STATUS0{self.status0_reads+=1;}self.dma[o/4]}
        fn dma_write(&mut self,o:usize,v:u32){self.dma[o/4]=v;}
        fn copy_frame(&mut self,_:usize,dst:&mut [u8])->bool{dst.fill(0x42);true}
    }
    impl TransportIo for Mock{fn copy_tx(&mut self,_:usize,_:&[u8])->bool{self.tx_copy+=1;true}}
    struct ParkMock {
        bssid_low:u32,
        srev: u32,
        pending: bool,
        done: bool,
        fail_invalidate: bool,
        bssid: u32,
        diag: u32,
        keys: [[u32; 8]; 4],
        writes: usize,
    }

    impl ParkMock {
        fn new() -> Self {
            Self { bssid_low:0x0403_0202,srev: 0x78, pending: false, done: true, fail_invalidate: false,
                   bssid: 0x0123_4567, diag: 0x40, keys: [[0x99; 8]; 4], writes: 0 }
        }
    }

    impl RegisterIo for ParkMock {
        fn read(&mut self, o: usize) -> u32 {
            match o {
                AR5K_SREV => self.srev,
                AR5K_BSS_ID1 => self.bssid,
                AR5K_BSS_ID0 => self.bssid_low,
                AR5K_DIAG_SW_5211 => self.diag,
                0x0840 | 0x0880 => 0,
                0x0a00 => u32::from(self.pending),
                0x0a04..=0x0a24 => 0,
                _ if (AR5K_KEYTABLE_0 + 32..AR5K_KEYTABLE_0 + 160).contains(&o) => {
                    let index = o - AR5K_KEYTABLE_0 - 32;
                    self.keys[index / 32][(index % 32) / 4]
                }
                _ => panic!("unexpected read {o:x}"),
            }
        }

        fn write(&mut self, o: usize, v: u32) {
            self.writes += 1;
            if o == AR5K_BSS_ID0 {self.bssid_low=v;}
            else if o == AR5K_BSS_ID1 {
                self.bssid = v;
            } else if o==AR5K_DIAG_SW_5211{
                self.diag=v;
            } else {
                assert!((AR5K_KEYTABLE_0 + 32..AR5K_KEYTABLE_0 + 160).contains(&o));
                let index = o - AR5K_KEYTABLE_0 - 32;
                if !self.fail_invalidate || index % 32 != 28 {
                    self.keys[index / 32][(index % 32) / 4] = v;
                }
            }
        }

        fn delay_ms(&mut self, _: u32) -> bool { true }
    }

    impl ScanIo for ParkMock {
        fn dma_read(&mut self, o: usize) -> u32 {
            match o {
                TX_DATA => 0x43800,
                TX_STATUS1 => u32::from(self.done),
                _ => panic!("unexpected DMA read {o:x}"),
            }
        }
        fn dma_write(&mut self, _: usize, _: u32) { panic!("disconnect rewrote DMA") }
        fn copy_frame(&mut self, _: usize, _: &mut [u8]) -> bool { panic!("disconnect received a packet") }
    }

    #[test]
    fn retained_ap_and_raw_receive_setup_touch_only_intended_registers(){
        let mut m=ParkMock::new();
        assert!(!enable_raw_rx(&mut m,0x79));
        assert!(!set_retained_aid(&mut m,&[4,2,3,4,0x67,0x45],17));
        assert_eq!(m.writes,0);
        assert!(enable_raw_rx(&mut m,0x78));
        assert_eq!(m.diag,0x50);
        assert!(set_retained_aid(&mut m,&[2,2,3,4,0x67,0x45],17));
        assert_eq!(m.bssid,0x0011_4567);
        assert_eq!(m.writes,2);
    }

    #[test]
    fn retarget_requires_expected_parked_bssid_and_only_writes_its_two_words(){
        let mut m=ParkMock::new();
        let old=[2,2,3,4,0x67,0x45];
        let new=[2,4,5,6,0x11,0x22];
        assert!(!retarget_parked_bssid(&mut m,&old,&new,0x78)); // AID is still armed
        m.bssid=0x4567;
        assert!(!retarget_parked_bssid(&mut m,&old,&new,0x79));
        assert!(!retarget_parked_bssid(&mut m,&old,&[1,0,0,0,0,1],0x78));
        assert!(!retarget_parked_bssid(&mut m,&new,&old,0x78));
        assert_eq!(m.writes,0);
        assert!(retarget_parked_bssid(&mut m,&old,&new,0x78));
        assert_eq!((m.bssid_low,m.bssid,m.writes),(0x0605_0402,0x2211,2));
    }

    #[test]
    fn logical_disconnect_clears_old_key_controls_without_touching_dma_or_rings() {
        let region = Region::new(0x20000, 0x40000).unwrap();
        let mut m = ParkMock::new();
        assert!(park_association(&mut m, region, 0x78));
        assert_eq!(m.bssid, 0x4567);
        assert_eq!(m.keys, [[0, 0, 0, 0, 0, AR5K_KEYTABLE_TYPE_CLR, 0, 0]; 4]);
        assert_eq!(m.writes, 33);
    }

    #[test]
    fn logical_disconnect_refuses_unsafe_conditions_without_register_writes() {
        let region = Region::new(0x20000, 0x40000).unwrap();
        for condition in 0..3 {
            let mut m = ParkMock::new();
            match condition {
                0 => m.srev = u32::MAX,
                1 => m.pending = true,
                _ => m.done = false,
            }
            assert!(!park_association(&mut m, region, 0x78));
            assert_eq!(m.writes, 0);
        }
    }

    #[test]
    fn failed_key_readback_cannot_report_a_clean_disconnect() {
        let mut m = ParkMock::new();
        m.fail_invalidate = true;
        assert!(!park_association(&mut m, Region::new(0x20000, 0x40000).unwrap(), 0x78));
    }

    #[test]fn busy_queue_never_touches_descriptor(){
        let mut m=Mock{dma:[0;4096],busy:true,pending:0,tx_copy:0,complete:true,status0:1,status0_reads:0};
        let mut t=Transport{io:&mut m,region:Region::new(0x20000,0x40000).unwrap(),sta:[2;6],ap:[4;6],rx_index:0};
        assert!(!t.transmit(&[1;60],0x1b));assert_eq!(m.tx_copy,0);
    }
    #[test]fn disabled_queue_with_pending_frames_cannot_reuse_dma_storage(){
        let mut m=Mock{dma:[0xfeed;4096],busy:false,pending:1,tx_copy:0,complete:true,status0:1,status0_reads:0};
        let mut t=Transport{io:&mut m,region:Region::new(0x20000,0x40000).unwrap(),sta:[2;6],ap:[4;6],rx_index:0};
        assert!(!t.transmit(&[1;60],0x1b));
        assert_eq!(m.tx_copy,0);
        assert_eq!(m.dma[(TX_DESC_OFF+4)/4],0xfeed);
    }
    #[test]
    fn timeout_recovers_after_verified_stop_and_pins_if_stop_fails() {
        let region = Region::new(0x20000, 0x40000).unwrap();
        let mut m = Mock { dma: [0; 4096], busy: false, pending: 0, tx_copy: 0, complete: false,status0:1,status0_reads:0 };
        let mut t = Transport { io: &mut m, region, sta: [2; 6], ap: [4; 6], rx_index: 0 };
        // When stop_tx succeeds, TX_DATA is cleared so subsequent TX recovers.
        assert!(!t.transmit(&[1; 60], 0x1b));
        assert_eq!(m.tx_copy, 1);
        assert_eq!(m.dma[TX_DATA / 4], 0);
        m.complete = true;
        let mut t = Transport { io: &mut m, region, sta: [2; 6], ap: [4; 6], rx_index: 0 };
        assert!(t.transmit(&[2; 60], 0x1b));
        assert_eq!(m.tx_copy, 2);
        // When stop_tx fails (QCU stuck busy), TX_DATA remains pinned fail-closed.
        m.complete = false;
        m.pending = 1;
        let mut t = Transport { io: &mut m, region, sta: [2; 6], ap: [6; 6], rx_index: 0 };
        assert!(!t.transmit(&[3; 60], 0x1b));
        assert_eq!(m.tx_copy, 2);
    }

    #[test]
    fn foreign_descriptor_pointer_is_not_valid_even_with_done() {
        let region = Region::new(0x20000, 0x40000).unwrap();
        let mut m = Mock { dma: [0; 4096], busy: false, pending: 0, tx_copy: 0, complete: true,status0:1,status0_reads:0 };
        m.dma[TX_DATA / 4] = region.physical;
        m.dma[TX_STATUS1 / 4] = TX_DONE;
        let mut t = Transport { io: &mut m, region, sta: [2; 6], ap: [4; 6], rx_index: 0 };
        assert!(!t.transmit(&[2; 60], 0x1b));
        assert_eq!(m.tx_copy, 0);
    }

    #[test]
    fn auth_returns_the_existing_status0_read_only_for_valid_failure() {
        for (word,expected) in [(0,(AuthTx::DoneNotOk,Some(0))),
                               (0xffff_0062,(AuthTx::DoneNotOk,Some(0xffff_0062))),
                               (u32::MAX,(AuthTx::BadStatus,None)),(1,(AuthTx::DoneOk,None))] {
            let mut m=Mock{dma:[0;4096],busy:false,pending:0,tx_copy:0,complete:true,
                           status0:word,status0_reads:0};
            let mut t=Transport{io:&mut m,region:Region::new(0x20000,0x40000).unwrap(),
                                sta:[2;6],ap:[4;6],rx_index:0};
            assert_eq!(t.send_auth(&[1;60]),expected);
            assert_eq!((m.tx_copy,m.status0_reads),(1,1));
        }
    }
    #[test]fn transmit_completion(){
        let mut m=Mock{dma:[0;4096],busy:false,pending:0,tx_copy:0,complete:true,status0:1,status0_reads:0};
        let mut t=Transport{io:&mut m,region:Region::new(0x20000,0x40000).unwrap(),sta:[2;6],ap:[4;6],rx_index:0};
        assert!(t.transmit(&[1;60],0x1b));assert_eq!(m.tx_copy,1);assert_eq!(m.dma[(TX_DESC_OFF+4)/4],0x43800);
    }
}

pub fn install_group_checked(io:&mut impl RegisterIo,slot:u8,key:&[u8;16],mac:&[u8;6])->bool{
    if !(1..=3).contains(&slot)||mac[0]&1==0||io.read(AR5K_SREV)==u32::MAX{return false;}
    ar2413_install_ccmp_key(io,slot,key,Some(mac));
    let w=encode_ccmp_key_words(key,Some(mac));let o=AR5K_KEYTABLE_0+usize::from(slot)*32;
    io.read(o+20)==w[5]&&io.read(o+24)==w[6]&&io.read(o+28)==w[7]
}
