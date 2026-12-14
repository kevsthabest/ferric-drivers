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

/// Raw cause flags, separate from idle and ownership-release decisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnershipFlags { pub routed_to_firmware: bool, pub emulation_enabled: bool }

/// Compare only the relevant ownership registers, with the existing
/// aperture/PCI verification performed by the caller before and after.
pub fn ownership_flags(read: &mut impl FnMut(u32) -> u32) -> Result<OwnershipFlags, IdleError> {
    fn get(read: &mut impl FnMut(u32) -> u32) -> Result<(u32, u32, Option<u32>), IdleError> {
        let revision = read(0);
        if revision == u32::MAX { return Err(IdleError::Unavailable); }
        if revision & !0x100 != 0x10 { return Err(IdleError::UnsupportedRevision); }
        let control = read(CONTROL);
        if control == u32::MAX { return Err(IdleError::Unavailable); }
        let legacy = if revision & 0x100 == 0 { None } else {
            let value = read(0x100);
            if value == u32::MAX { return Err(IdleError::Unavailable); }
            Some(value)
        };
        Ok((revision, control, legacy))
    }
    let a = get(read)?;
    if a != get(read)? { return Err(IdleError::StateChanged); }
    Ok(OwnershipFlags { routed_to_firmware: a.1 & IR != 0,
        emulation_enabled: a.2.is_some_and(|v| v & 1 != 0) })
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

/// A cold root-hub observation, not a USB class probe or authority to start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RootAttachment { Present, Empty, Unknown }

pub fn root_attachment(read: &mut impl FnMut(u32) -> u32) -> RootAttachment {
    const RH_DESCRIPTOR_A: u32 = 0x48;
    const RH_PORT_STATUS: u32 = 0x54;
    const NO_POWER_SWITCHING: u32 = 1 << 9;
    const PORT_POWER: u32 = 1 << 8;
    const PORT_CONNECTED: u32 = 1;
    fn sample(read: &mut impl FnMut(u32) -> u32) -> Option<(u32, u16)> {
        let revision = read(0);
        if revision & !0x100 != 0x10 { return None; }
        let desc = read(RH_DESCRIPTOR_A);
        let count = desc & 0xff;
        if desc == u32::MAX || !(1..=15).contains(&count) { return None; }
        let mut mask = 0;
        for port in 0..count {
            let status = read(RH_PORT_STATUS + 4 * port);
            if status == u32::MAX || (desc & NO_POWER_SWITCHING == 0 && status & PORT_POWER == 0) {
                return None;
            }
            if status & PORT_CONNECTED != 0 { mask |= 1 << port; }
        }
        Some((desc, mask))
    }

    match (sample(read), sample(read)) {
        (Some(a), Some(b)) if a == b => {
            if a.1 == 0 { RootAttachment::Empty } else { RootAttachment::Present }
        }
        _ => RootAttachment::Unknown,
    }
}

#[cfg(test)]
mod root_attachment_tests {
    use super::*;
    use RootAttachment::*;

    #[test]
    fn scans_every_port_and_accepts_stable_connections() {
        assert_eq!(root_attachment(&mut |off| match off {
            0 => 0x110, 0x48 => 2, 0x54 => 0x100, 0x58 => 0x101,
            _ => panic!("unexpected register"),
        }), Present);
        assert_eq!(root_attachment(&mut |off| match off {
            0 => 0x10, 0x48 => 0x202, 0x54 | 0x58 => 0,
            _ => panic!("unexpected register"),
        }), Empty);
    }

    #[test]
    fn refuses_unknown_and_changing_ports() {
        for (desc, port) in [(0, 0x100), (16, 0x100), (2, u32::MAX), (2, 0)] {
            assert_eq!(root_attachment(&mut |off| match off {
                0 => 0x10, 0x48 => desc, _ => port,
            }), Unknown);
        }
        let mut samples = 0;
        assert_eq!(root_attachment(&mut |off| match off {
            0 => 0x10, 0x48 => 1,
            0x54 => { samples += 1; 0x100 | u32::from(samples == 1) }
            _ => panic!("unexpected register"),
        }), Unknown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_ir_emulation_both_and_neither() {
        for ir in [false, true] {
            for emu in [false, true] {
                let actual = ownership_flags(&mut |offset| match offset {
                    0 => 0x110, CONTROL => if ir { IR } else { 0 },
                    0x100 => u32::from(emu), _ => panic!("unexpected register"),
                });
                assert_eq!(actual, Ok(OwnershipFlags { routed_to_firmware: ir, emulation_enabled: emu }));
            }
        }
    }

    #[test]
    fn refuses_drift_and_unreadable_and_does_not_read_absent_legacy_register() {
        let mut n = 0;
        assert_eq!(ownership_flags(&mut |offset| match offset {
            0 => 0x10, CONTROL => { n += 1; if n == 1 { IR } else { 0 } },
            _ => panic!("unexpected register"),
        }), Err(IdleError::StateChanged));
        assert_eq!(ownership_flags(&mut |offset| match offset {
            0 => 0x110, CONTROL => IR, 0x100 => u32::MAX, _ => panic!("unexpected register"),
        }), Err(IdleError::Unavailable));
    }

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
