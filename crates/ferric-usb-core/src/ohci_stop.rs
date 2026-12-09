// SPDX-License-Identifier: GPL-2.0-only
//! Controller-side teardown check for the standalone OHCI owner.
//! OpenHCI 1.0a §§5.1.2.3 and 7.1 (HcControl/HcCommandStatus).
//! https://www.cs.usfca.edu/~cruse/cs698f11/hcir1_0a.pdf

use core::num::NonZeroU16;

const CONTROL: u32 = 0x04;
const COMMAND_STATUS: u32 = 0x08;
const INTERRUPT_STATUS: u32 = 0x0c;
const SCHEDULES: u32 = 0x3c; // PLE, IE, CLE, BLE
const FUNCTIONAL_STATE: u32 = 3 << 6;
const SUSPEND: u32 = 3 << 6;
const FIRMWARE_IRQ_ROUTE: u32 = 1 << 8;
const SOFTWARE_RESET: u32 = 1;
const OWNERSHIP_CHANGE_REQUEST: u32 = 1 << 3;
const UNRECOVERABLE_ERROR: u32 = 1 << 4;

pub trait OhciStopRegs {
    fn read(&mut self, offset: u32) -> u32;
    fn write(&mut self, offset: u32, value: u32);
}

/// Software reset completed; the controller reports suspend and no lists
/// enabled. This does not certify host memory visibility or DMA release.
#[derive(Debug, PartialEq, Eq)]
pub struct StopObserved(());

#[derive(Debug, PartialEq, Eq)]
pub enum StopError {
    RegistersUnavailable,
    FirmwareOwnsController,
    OwnershipChangePending,
    ResetAlreadyPending,
    ControllerFault,
    StopNotObserved,
}

/// For teardown only, after the standalone owner has quiesced clients,
/// established exclusive ownership and kept its mapping and DMA lease.
/// Issues just the software-reset command, not a root-hub reset, port
/// handoff, or a release of any resource. On any error the caller retains.
pub fn request_stop(
    regs: &mut impl OhciStopRegs,
    polls: NonZeroU16,
    mut wait: impl FnMut(),
) -> Result<StopObserved, StopError> {
    let (_, command) = snapshot(regs)?;
    if command & OWNERSHIP_CHANGE_REQUEST != 0 {
        return Err(StopError::OwnershipChangePending);
    }
    if command & SOFTWARE_RESET != 0 {
        return Err(StopError::ResetAlreadyPending);
    }
    // No writes to HcControl while suspended. HCR is a separate command.
    // Recheck control in every poll, so suspend alone is not enough.
    regs.write(COMMAND_STATUS, SOFTWARE_RESET);
    for poll in 0..polls.get() {
        let (control, command) = snapshot(regs)?;
        if command & OWNERSHIP_CHANGE_REQUEST != 0 {
            return Err(StopError::OwnershipChangePending);
        }
        if command & SOFTWARE_RESET == 0
            && control & FUNCTIONAL_STATE == SUSPEND
            && control & SCHEDULES == 0
        {
            return Ok(StopObserved(()));
        }
        if poll + 1 < polls.get() {
            wait();
        }
    }
    Err(StopError::StopNotObserved)
}

fn snapshot(regs: &mut impl OhciStopRegs) -> Result<(u32, u32), StopError> {
    // HcCommandStatus is sampled first, so the subsequent control read
    // cannot be an older pre-reset snapshot paired with reset completion.
    let command = regs.read(COMMAND_STATUS);
    let control = regs.read(CONTROL);
    let irq = regs.read(INTERRUPT_STATUS);
    if command == u32::MAX || control == u32::MAX || irq == u32::MAX {
        return Err(StopError::RegistersUnavailable);
    }
    if control & FIRMWARE_IRQ_ROUTE != 0 {
        return Err(StopError::FirmwareOwnsController);
    }
    if irq & UNRECOVERABLE_ERROR != 0 {
        return Err(StopError::ControllerFault);
    }
    Ok((control, command))
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use self::std::{collections::VecDeque, vec::Vec};

    type Snapshot = (u32, u32, u32); // command, control, interrupt status

    struct Mock {
        reads: VecDeque<(u32, u32)>,
        writes: Vec<(u32, u32)>,
    }

    impl OhciStopRegs for Mock {
        fn read(&mut self, offset: u32) -> u32 {
            let (expected, value) = self.reads.pop_front().expect("unexpected read");
            assert_eq!(offset, expected);
            value
        }
        fn write(&mut self, offset: u32, value: u32) {
            self.writes.push((offset, value));
        }
    }

    fn run(samples: &[Snapshot]) -> (Result<StopObserved, StopError>, Vec<(u32, u32)>, usize) {
        let reads = samples.iter().flat_map(|&(c, h, i)| {
            [(COMMAND_STATUS, c), (CONTROL, h), (INTERRUPT_STATUS, i)]
        }).collect();
        let mut mock = Mock { reads, writes: Vec::new() };
        let mut waits = 0;
        let result = request_stop(&mut mock, NonZeroU16::new(3).unwrap(), || waits += 1);
        assert!(mock.reads.is_empty());
        (result, mock.writes, waits)
    }

    #[test]
    fn requires_reset_clear_suspend_and_stopped_lists() {
        let (result, writes, waits) = run(&[
            (0, 2 << 6, 0),
            (SOFTWARE_RESET, SUSPEND, 0),
            (0, SUSPEND | SCHEDULES, 0),
            (0, SUSPEND, 0),
        ]);
        assert!(result.is_ok());
        assert_eq!(writes, [(COMMAND_STATUS, SOFTWARE_RESET)]);
        assert_eq!(waits, 2);
    }

    #[test]
    fn timeout_reports_no_stop() {
        let active = (SOFTWARE_RESET, 2 << 6, 0);
        let (result, writes, waits) = run(&[(0, 2 << 6, 0), active, active, active]);
        assert_eq!(result, Err(StopError::StopNotObserved));
        assert_eq!(writes, [(COMMAND_STATUS, SOFTWARE_RESET)]);
        assert_eq!(waits, 2);
    }

    #[test]
    fn ignores_neither_firmware_ownership_nor_a_reset_already_in_progress() {
        for (sample, expected) in [
            ((0, FIRMWARE_IRQ_ROUTE, 0), StopError::FirmwareOwnsController),
            ((OWNERSHIP_CHANGE_REQUEST, 0, 0), StopError::OwnershipChangePending),
            ((SOFTWARE_RESET, SUSPEND, 0), StopError::ResetAlreadyPending),
            ((0, SUSPEND, UNRECOVERABLE_ERROR), StopError::ControllerFault),
            ((0, u32::MAX, 0), StopError::RegistersUnavailable),
        ] {
            let (result, writes, waits) = run(&[sample]);
            assert_eq!(result, Err(expected));
            assert!(writes.is_empty());
            assert_eq!(waits, 0);
        }
    }

    #[test]
    fn lost_or_faulted_controller_after_request_does_not_count_as_stopped() {
        for (sample, expected) in [
            ((u32::MAX, SUSPEND, 0), StopError::RegistersUnavailable),
            ((0, SUSPEND, UNRECOVERABLE_ERROR), StopError::ControllerFault),
            ((0, SUSPEND | FIRMWARE_IRQ_ROUTE, 0), StopError::FirmwareOwnsController),
        ] {
            let (result, writes, waits) = run(&[(0, 2 << 6, 0), sample]);
            assert_eq!(result, Err(expected));
            assert_eq!(writes, [(COMMAND_STATUS, SOFTWARE_RESET)]);
            assert_eq!(waits, 0);
        }
    }
}
