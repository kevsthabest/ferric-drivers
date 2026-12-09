//! Controller-side halt contract for the standalone USB resident.
//! The legacy FERRIC.JLM exit path does not use this helper yet.

use core::num::NonZeroU16;

use crate::regs::{op, usbcmd, usbsts, EhciRegs};

/// Controller is stopped; this does not prove host-memory writes drained.
#[derive(Debug, Eq, PartialEq)]
pub struct HaltObserved(());

#[derive(Debug, Eq, PartialEq)]
pub enum HaltError {
    RegistersUnavailable,
    ResetInProgress,
    HostSystemError,
    StopCommandNotApplied,
    StopNotObserved,
}

/// Request a halt and require a positive status sample. The owner must keep
/// the mapping and serialize register access for the entire attempt. The
/// delay callback runs between samples, never after success or the last poll.
/// No port routing, DMA release, interrupt unhook or state clearing occurs.
pub fn request_halt(
    regs: &mut impl EhciRegs,
    polls: NonZeroU16,
    mut wait: impl FnMut(),
) -> Result<HaltObserved, HaltError> {
    // Refuse detached/faulted MMIO before attempting a command write.
    let before = regs.op_read(op::USBSTS);
    let cmd = regs.op_read(op::USBCMD);
    if before == u32::MAX || cmd == u32::MAX {
        return Err(HaltError::RegistersUnavailable);
    }
    if before & usbsts::HOST_ERROR != 0 {
        return Err(HaltError::HostSystemError);
    }
    if cmd & (usbcmd::HCRESET | usbcmd::LIGHT_RESET) != 0 {
        return Err(HaltError::ResetInProgress);
    }

    let disable = usbcmd::RUN | usbcmd::ASE | usbcmd::PSE | usbcmd::IAA_DOORBELL;
    regs.op_write(op::USBCMD, cmd & !disable);
    let running = usbsts::ASYNC_STATUS | usbsts::PERIODIC_STATUS;
    for sample in 0..polls.get() {
        let sts = regs.op_read(op::USBSTS);
        if sts == u32::MAX {
            return Err(HaltError::RegistersUnavailable);
        }
        if sts & usbsts::HOST_ERROR != 0 {
            return Err(HaltError::HostSystemError);
        }
        if sts & usbsts::HCHALTED != 0 && sts & running == 0 {
            let readback = regs.op_read(op::USBCMD);
            if readback == u32::MAX {
                return Err(HaltError::RegistersUnavailable);
            }
            if readback & (usbcmd::HCRESET | usbcmd::LIGHT_RESET) != 0 {
                return Err(HaltError::ResetInProgress);
            }
            if readback & disable != 0 {
                return Err(HaltError::StopCommandNotApplied);
            }
            return Ok(HaltObserved(()));
        }
        if sample + 1 < polls.get() {
            wait();
        }
    }
    Err(HaltError::StopNotObserved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, vec::Vec};

    struct Mock {
        command: u32,
        statuses: VecDeque<u32>,
        writes: Vec<(u32, u32)>,
        apply_write: bool,
    }

    impl EhciRegs for Mock {
        fn op_read(&mut self, offset: u32) -> u32 {
            match offset {
                op::USBCMD => self.command,
                op::USBSTS => self.statuses.pop_front().expect("unexpected status poll"),
                _ => panic!("unexpected register read: {offset}"),
            }
        }

        fn op_write(&mut self, offset: u32, value: u32) {
            self.writes.push((offset, value));
            if self.apply_write { self.command = value; }
        }
    }

    fn run(command: u32, statuses: &[u32]) -> (Result<HaltObserved, HaltError>, Mock, usize) {
        let mut mock = Mock { command, statuses: statuses.iter().copied().collect(), writes: Vec::new(), apply_write: true };
        let mut waits = 0;
        let result = request_halt(&mut mock, NonZeroU16::new(3).unwrap(), || waits += 1);
        (result, mock, waits)
    }

    #[test]
    fn waits_for_halted_and_both_schedules_off() {
        let preserve = 1 << 16;
        let (result, mock, waits) = run(
            preserve | usbcmd::RUN | usbcmd::ASE | usbcmd::PSE | usbcmd::IAA_DOORBELL,
            &[0, usbsts::HCHALTED | usbsts::ASYNC_STATUS, usbsts::HCHALTED | usbsts::PERIODIC_STATUS, usbsts::HCHALTED],
        );
        assert!(result.is_ok());
        assert_eq!(mock.writes, [(op::USBCMD, preserve)]);
        assert_eq!(waits, 2);
    }

    #[test]
    fn unchanged_run_command_refuses_even_with_halted_status() {
        let mut mock = Mock {
            command: usbcmd::RUN, statuses: [0, usbsts::HCHALTED].into(),
            writes: Vec::new(), apply_write: false,
        };
        assert_eq!(
            request_halt(&mut mock, NonZeroU16::new(1).unwrap(), || unreachable!()),
            Err(HaltError::StopCommandNotApplied),
        );
    }

    #[test]
    fn timeout_never_returns_a_halt_witness() {
        let (result, mock, waits) = run(usbcmd::RUN, &[0, 0, 0, 0]);
        assert_eq!(result, Err(HaltError::StopNotObserved));
        assert_eq!(mock.writes, [(op::USBCMD, 0)]);
        assert_eq!(waits, 2);
    }

    #[test]
    fn reset_or_unavailable_initial_reads_do_not_write() {
        for (cmd, status, reason) in [
            (usbcmd::HCRESET, 0, HaltError::ResetInProgress),
            (usbcmd::LIGHT_RESET, 0, HaltError::ResetInProgress),
            (u32::MAX, 0, HaltError::RegistersUnavailable),
            (0, u32::MAX, HaltError::RegistersUnavailable),
            (usbcmd::RUN, usbsts::HOST_ERROR, HaltError::HostSystemError),
        ] {
            let (result, mock, waits) = run(cmd, &[status]);
            assert_eq!(result, Err(reason));
            assert!(mock.writes.is_empty());
            assert_eq!(waits, 0);
        }
    }

    #[test]
    fn lost_or_faulted_controller_is_not_a_halted_controller() {
        for (status, reason) in [
            (u32::MAX, HaltError::RegistersUnavailable),
            (usbsts::HCHALTED | usbsts::HOST_ERROR, HaltError::HostSystemError),
        ] {
            let (result, mock, waits) = run(usbcmd::RUN, &[0, status]);
            assert_eq!(result, Err(reason));
            assert_eq!(mock.writes, [(op::USBCMD, 0)]);
            assert_eq!(waits, 0);
        }
    }
}
