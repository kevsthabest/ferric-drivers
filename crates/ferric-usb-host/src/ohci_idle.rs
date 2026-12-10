// SPDX-License-Identifier: GPL-2.0-only
//! Read-only check before taking an idle OHCI from PCI admission to start.
//! Controller state only: no claim about DMA drain or firmware handoff.

const CONTROL: u32 = 0x04;
const COMMAND_STATUS: u32 = 0x08;
const INTERRUPT_STATUS: u32 = 0x0c;
const SCHEDULES: u32 = 0x3c;
const HCFS: u32 = 3 << 6;
const IR: u32 = 1 << 8;
const UE: u32 = 1 << 4;

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdleError {
    Unavailable = 0x21,
    UnsupportedRevision = 0x22,
    FirmwareOwned = 0x23,
    ControllerActive = 0x24,
    CommandPending = 0x25,
    PublishedQueue = 0x26,
    ControllerFault = 0x27,
    StateChanged = 0x28,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Snapshot {
    revision: u32,
    control: u32,
    legacy_control: u32,
    hcca: u32,
    control_head: u32,
    control_current: u32,
    bulk_head: u32,
    bulk_current: u32,
    period_current: u32,
    done: u32,
}

fn sample(read: &mut impl FnMut(u32) -> u32) -> Result<Snapshot, IdleError> {
    let mut get = |off| {
        let value = read(off);
        if value == u32::MAX { Err(IdleError::Unavailable) } else { Ok(value) }
    };
    let revision = get(0)?;
    if revision & !0x100 != 0x10 { return Err(IdleError::UnsupportedRevision); }
    let control = get(CONTROL)?;
    let legacy_control = if revision & 0x100 != 0 { get(0x100)? } else { 0 };
    if control & IR != 0 || legacy_control & 1 != 0 { return Err(IdleError::FirmwareOwned); }
    if control & SCHEDULES != 0 || !matches!(control & HCFS, 0 | 0xc0) {
        return Err(IdleError::ControllerActive);
    }
    if get(COMMAND_STATUS)? & 0xf != 0 { return Err(IdleError::CommandPending); }
    if get(INTERRUPT_STATUS)? & UE != 0 { return Err(IdleError::ControllerFault); }
    let evidence = Snapshot {
        revision, control, legacy_control, hcca: get(0x18)?, period_current: get(0x1c)?,
        control_head: get(0x20)?, control_current: get(0x24)?,
        bulk_head: get(0x28)?, bulk_current: get(0x2c)?, done: get(0x30)?,
    };
    if evidence.hcca | evidence.period_current | evidence.control_head | evidence.control_current
        | evidence.bulk_head | evidence.bulk_current | evidence.done != 0
    { return Err(IdleError::PublishedQueue); }
    Ok(evidence)
}

/// Read the same controller coherently twice while the separate PCI owner
/// holds it and has already confirmed bus master off. Only Reset and Suspend
/// with no scheduled or published lists are candidates for an initial start.
/// Root-hub change bits do not need to be stationary.
pub fn check(read: &mut impl FnMut(u32) -> u32) -> Result<(), IdleError> {
    observe(read)
}

/// Classify two read-only snapshots. When bus mastering is still on, an OK
/// observation is evidence only, not DMA quiescence or permission to start.
pub fn observe(read: &mut impl FnMut(u32) -> u32) -> Result<(), IdleError> {
    let first = sample(read)?;
    let second = sample(read)?;
    if first != second { Err(IdleError::StateChanged) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn idle(off: u32) -> u32 { if off == 0 { 0x10 } else { 0 } }

    #[test]
    fn accepts_reset_and_suspend_with_or_without_legacy_capability() {
        for (rev, state) in [(0x10, 0), (0x110, 0xc0)] {
            assert_eq!(check(&mut |off| match off {0 => rev, CONTROL => state, _ => 0}), Ok(()));
        }
    }

    #[test]
    fn refuses_any_transfer_publication_or_unavailable_register() {
        for off in [0x18,0x1c,0x20,0x24,0x28,0x2c,0x30] {
            assert_eq!(check(&mut |reg| if reg == off { 0x1000 } else { idle(reg) }),
                Err(IdleError::PublishedQueue));
        }
        assert_eq!(check(&mut |off| if off == 0x30 { u32::MAX } else { idle(off) }),
            Err(IdleError::Unavailable));
    }

    #[test]
    fn refuses_firmware_owner_active_lists_command_and_fault() {
        assert_eq!(check(&mut |off| match off { 0 => 0x110, 0x100 => 1, _ => 0 }),
            Err(IdleError::FirmwareOwned));
        for (off, val, want) in [
            (0, 0x11, IdleError::UnsupportedRevision),
            (CONTROL, IR, IdleError::FirmwareOwned),
            (CONTROL, 4, IdleError::ControllerActive),
            (CONTROL, 0x80, IdleError::ControllerActive),
            (COMMAND_STATUS, 1, IdleError::CommandPending),
            (INTERRUPT_STATUS, UE, IdleError::ControllerFault),
        ] {
            assert_eq!(check(&mut |reg| if reg == off { val } else { idle(reg) }), Err(want));
        }
    }

    #[test]
    fn detects_late_state_change_without_treating_root_hub_notification_as_fault() {
        let mut states = [0,0xc0].into_iter();
        assert_eq!(check(&mut |off| if off == CONTROL { states.next().unwrap() } else { idle(off) }),
            Err(IdleError::StateChanged));
        let mut irq = [0,1 << 6].into_iter();
        assert_eq!(check(&mut |off| if off == INTERRUPT_STATUS { irq.next().unwrap() } else { idle(off) }),
            Ok(()));
    }
}
