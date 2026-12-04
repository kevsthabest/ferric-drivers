//! A fail-closed ownership gate for a future opt-in EHCI async provider.
//! See Intel EHCI 1.0 §4.8.2 and EHCI 1.1 async doorbell semantics.
//! No MMIO, runtime wiring, or claim of physical controller qualification.

use crate::regs::{EhciRegs, op, usbcmd, usbsts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub async_schedule_active: bool,
    pub doorbell_pending: bool,
    pub async_advance: bool,
}

/// Exclusively owned async schedule. IRQ handlers must not clear the IAA
/// bit while the gate owns it. Missing/untrusted MMIO samples must be None.
pub trait AsyncIo {
    /// Publish the schedule without the active QH, with ordering sufficient
    /// for the subsequent doorbell. Repeating this operation must be safe.
    /// False means the unlink has not been established.
    fn publish_unlink(&mut self) -> bool;
    fn sample(&mut self) -> Option<Observation>;
    /// Write only Interrupt on Async Advance, the W1C status bit.
    /// Order the write before subsequent samples.
    fn clear_async_advance(&mut self);
    /// Ring once. Order the write before subsequent samples.
    fn ring_async_doorbell(&mut self);
}

/// Register-backed adapter for the future provider. The caller must own
/// the controller and arrange schedule-memory ordering in its unlink
/// operation. This wrapper is not installed in the resident driver.
pub struct RegisterIo<'a, R, U> {
    regs: &'a mut R,
    unlink: U,
    last_command: Option<u32>,
}

impl<'a, R, U> RegisterIo<'a, R, U> {
    pub fn new(regs: &'a mut R, unlink: U) -> Self {
        Self {
            regs,
            unlink,
            last_command: None,
        }
    }
}

impl<R: EhciRegs, U: FnMut() -> bool> AsyncIo for RegisterIo<'_, R, U> {
    fn publish_unlink(&mut self) -> bool {
        (self.unlink)()
    }

    fn sample(&mut self) -> Option<Observation> {
        let cmd = self.regs.op_read(op::USBCMD);
        let sts = self.regs.op_read(op::USBSTS);
        self.last_command = None;
        if cmd == u32::MAX || sts == u32::MAX || sts & usbsts::HOST_ERROR != 0 {
            return None;
        }
        let active = cmd & (usbcmd::RUN | usbcmd::ASE) == usbcmd::RUN | usbcmd::ASE
            && cmd & (usbcmd::HCRESET | usbcmd::LIGHT_RESET) == 0
            && sts & usbsts::HCHALTED == 0
            && sts & usbsts::ASYNC_STATUS != 0;
        let pending = cmd & usbcmd::IAA_DOORBELL != 0;
        let ack = sts & usbsts::ASYNC_ADVANCE != 0;
        if active && !pending && !ack {
            self.last_command = Some(cmd);
        }
        Some(Observation {
            async_schedule_active: active,
            doorbell_pending: pending,
            async_advance: ack,
        })
    }

    fn clear_async_advance(&mut self) {
        self.last_command = None;
        // Do not rewrite other W1C flags, even if they were observed set.
        self.regs.op_write(op::USBSTS, usbsts::ASYNC_ADVANCE);
    }

    fn ring_async_doorbell(&mut self) {
        if let Some(before) = self.last_command.take() {
            self.regs
                .op_write(op::USBCMD, before | usbcmd::IAA_DOORBELL);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    Owned,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// No QH or shared DMA arena is reusable yet.
    Retained,
    /// The active retirement is proved. Do not call this for another
    /// controller's DMA memory or use it to release unrelated leases.
    Reusable,
    /// No retirement requested. This is not positive retirement proof.
    NotRetiring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    Owned,
    Unlink,
    ClearBeforeRing,
    AwaitAck,
    ClearAfterAck,
}

/// Keep exactly one durable instance per provider-owned async arena.
/// Reservation must precede *any* descriptor publication or arena reuse.
/// This gate guards reclamation independent of the transfer verdict.
#[derive(Default)]
pub struct Gate {
    phase: Phase,
}

impl Gate {
    /// Require a working, idle doorbell before handing the arena out.
    /// Stale status alone is allowed here, but has to clear before a new
    /// unlink doorbell can be issued.
    pub fn reserve(&mut self, io: &mut impl AsyncIo) -> Result<(), Busy> {
        if self.phase != Phase::Idle {
            return Err(Busy::Owned);
        }
        let obs = io.sample().ok_or(Busy::Unavailable)?;
        if !obs.async_schedule_active || obs.doorbell_pending {
            return Err(Busy::Unavailable);
        }
        self.phase = Phase::Owned;
        Ok(())
    }

    /// Transfer may have completed, errored or timed out. Either way,
    /// request retirement before the arena may be reused.
    pub fn request_retirement(&mut self) {
        if self.phase == Phase::Owned {
            self.phase = Phase::Unlink;
        }
    }

    /// Advance at most one step. The caller controls its wait deadline; on
    /// timeout it must retain the arena and this state, not discard/reset it.
    pub fn poll(&mut self, io: &mut impl AsyncIo) -> Progress {
        match self.phase {
            Phase::Idle | Phase::Owned => return Progress::NotRetiring,
            Phase::Unlink => {
                if io.publish_unlink() {
                    self.phase = Phase::ClearBeforeRing;
                }
            }
            Phase::ClearBeforeRing => {
                let Some(o) = io.sample() else {
                    return Progress::Retained;
                };
                if o.async_schedule_active && !o.doorbell_pending {
                    if o.async_advance {
                        // Still stale: require a fresh, observed zero.
                        io.clear_async_advance();
                    } else {
                        io.ring_async_doorbell();
                        self.phase = Phase::AwaitAck;
                    }
                }
            }
            Phase::AwaitAck => {
                let Some(o) = io.sample() else {
                    return Progress::Retained;
                };
                // A deasserted doorbell without the fresh status bit
                // cannot be used as a completion witness.
                if o.async_schedule_active && !o.doorbell_pending && o.async_advance {
                    io.clear_async_advance();
                    self.phase = Phase::ClearAfterAck;
                }
            }
            Phase::ClearAfterAck => {
                let Some(o) = io.sample() else {
                    return Progress::Retained;
                };
                if o.async_schedule_active && !o.doorbell_pending {
                    if o.async_advance {
                        io.clear_async_advance();
                    } else {
                        self.phase = Phase::Idle;
                        return Progress::Reusable;
                    }
                }
            }
        }
        Progress::Retained
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        observation: Option<Observation>,
        unlink_ok: bool,
        clear_sticks: bool,
        unlinks: u8,
        clears: u8,
        rings: u8,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                observation: Some(Observation {
                    async_schedule_active: true,
                    doorbell_pending: false,
                    async_advance: false,
                }),
                unlink_ok: true,
                clear_sticks: true,
                unlinks: 0,
                clears: 0,
                rings: 0,
            }
        }

        fn complete(&mut self) {
            let o = self.observation.as_mut().unwrap();
            o.doorbell_pending = false;
            o.async_advance = true;
        }
    }

    impl AsyncIo for Fake {
        fn publish_unlink(&mut self) -> bool {
            self.unlinks += 1;
            self.unlink_ok
        }

        fn sample(&mut self) -> Option<Observation> {
            self.observation
        }

        fn clear_async_advance(&mut self) {
            self.clears += 1;
            if self.clear_sticks {
                self.observation.as_mut().unwrap().async_advance = false;
            }
        }

        fn ring_async_doorbell(&mut self) {
            assert!(self.unlinks > 0 && self.unlink_ok);
            let o = self.observation.as_mut().unwrap();
            assert!(!o.async_advance && !o.doorbell_pending);
            o.doorbell_pending = true;
            self.rings += 1;
        }
    }

    #[test]
    fn register_adapter_rejects_bad_mmio_and_only_acks_iaa() {
        struct Registers {
            cmd: u32,
            sts: u32,
            write: Option<(u32, u32)>,
        }
        impl EhciRegs for Registers {
            fn op_read(&mut self, at: u32) -> u32 {
                match at {
                    op::USBCMD => self.cmd,
                    op::USBSTS => self.sts,
                    _ => panic!("unexpected offset"),
                }
            }
            fn op_write(&mut self, at: u32, value: u32) {
                self.write = Some((at, value));
            }
        }
        let mut regs = Registers {
            cmd: usbcmd::RUN | usbcmd::ASE | usbcmd::PSE,
            sts: usbsts::ASYNC_STATUS | usbsts::USBINT,
            write: None,
        };
        let mut io = RegisterIo::new(&mut regs, || true);
        assert!(io.sample().unwrap().async_schedule_active);
        io.ring_async_doorbell();
        assert_eq!(
            io.regs.write,
            Some((op::USBCMD, io.regs.cmd | usbcmd::IAA_DOORBELL))
        );
        io.regs.write = None;
        io.ring_async_doorbell();
        assert_eq!(io.regs.write, None);
        io.regs.sts |= usbsts::ASYNC_ADVANCE;
        assert!(io.sample().unwrap().async_advance);
        io.clear_async_advance();
        assert_eq!(io.regs.write, Some((op::USBSTS, usbsts::ASYNC_ADVANCE)));
        io.regs.sts |= usbsts::HOST_ERROR;
        assert_eq!(io.sample(), None);
        io.regs.cmd = u32::MAX;
        io.regs.sts = usbsts::ASYNC_STATUS;
        assert_eq!(io.sample(), None);
        io.regs.cmd = usbcmd::RUN | usbcmd::ASE;
        io.regs.sts |= usbsts::HCHALTED;
        assert!(!io.sample().unwrap().async_schedule_active);
    }

    #[test]
    fn completed_transfer_is_not_reusable_until_fresh_ack_clears() {
        let mut io = Fake::new();
        let mut gate = Gate::default();
        assert_eq!(gate.poll(&mut io), Progress::NotRetiring);
        assert_eq!(gate.reserve(&mut io), Ok(()));
        assert_eq!(gate.reserve(&mut io), Err(Busy::Owned));
        gate.request_retirement();
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        io.complete();
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(gate.poll(&mut io), Progress::Reusable);
        assert_eq!((io.unlinks, io.rings, io.clears), (1, 1, 1));
        assert_eq!(gate.reserve(&mut io), Ok(()));
    }

    #[test]
    fn stale_ack_must_clear_before_ringing() {
        let mut io = Fake::new();
        io.complete();
        io.clear_sticks = false;
        let mut gate = Gate::default();
        gate.reserve(&mut io).unwrap();
        gate.request_retirement();
        for _ in 0..4 {
            assert_eq!(gate.poll(&mut io), Progress::Retained);
        }
        assert_eq!(io.rings, 0);
        assert_eq!(gate.reserve(&mut io), Err(Busy::Owned));
        io.clear_sticks = true;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(io.rings, 0);
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(io.rings, 1);
    }

    #[test]
    fn absent_ack_prevents_reuse_and_late_ack_retires_without_rering() {
        let mut io = Fake::new();
        let mut gate = Gate::default();
        gate.reserve(&mut io).unwrap();
        gate.request_retirement();
        gate.poll(&mut io);
        gate.poll(&mut io);
        // Emulate a doorbell bit that drops without providing an ACK.
        io.observation.as_mut().unwrap().doorbell_pending = false;
        for _ in 0..20 {
            gate.request_retirement();
            assert_eq!(gate.poll(&mut io), Progress::Retained);
            assert_eq!(gate.reserve(&mut io), Err(Busy::Owned));
        }
        assert_eq!((io.unlinks, io.rings, io.clears), (1, 1, 0));
        io.complete();
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(gate.poll(&mut io), Progress::Reusable);
    }

    #[test]
    fn failed_unlink_and_missing_controller_evidence_stay_retained() {
        let mut io = Fake::new();
        let mut gate = Gate::default();
        io.observation = None;
        assert_eq!(gate.reserve(&mut io), Err(Busy::Unavailable));
        io = Fake::new();
        gate.reserve(&mut io).unwrap();
        gate.request_retirement();
        io.unlink_ok = false;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(io.rings, 0);
        io.unlink_ok = true;
        gate.poll(&mut io);
        io.observation = None;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(io.rings, 0);
        io.observation = Fake::new().observation;
        gate.poll(&mut io);
        io.complete();
        io.observation.as_mut().unwrap().async_schedule_active = false;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(io.clears, 0);
        assert_eq!(gate.reserve(&mut io), Err(Busy::Owned));
    }

    #[test]
    fn acknowledgements_wait_for_the_doorbell_and_status_to_clear() {
        let mut io = Fake::new();
        let mut gate = Gate::default();
        gate.reserve(&mut io).unwrap();
        gate.request_retirement();
        gate.poll(&mut io);
        gate.poll(&mut io);
        io.observation.as_mut().unwrap().async_advance = true;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(io.clears, 0);
        io.complete();
        io.clear_sticks = false;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(gate.reserve(&mut io), Err(Busy::Owned));
        io.clear_sticks = true;
        assert_eq!(gate.poll(&mut io), Progress::Retained);
        assert_eq!(gate.poll(&mut io), Progress::Reusable);
    }
}
