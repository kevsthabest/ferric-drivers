// SPDX-License-Identifier: GPL-2.0-only
//! Fixed-window, decode-off EHCI BAR rehearsal. No native writer is supplied.

use crate::{
    ehci::{bar_blocks_window, is_host_bridge, pci_bridge_window_blocks},
    ohci_admission::Slot,
};

const EHCI: Slot = match Slot::bus0(0x0c, 2) { Some(s) => s, None => unreachable!() };
const COMPANION: Slot = match Slot::bus0(0x0c, 1) { Some(s) => s, None => unreachable!() };
const PRIMARY: Slot = match Slot::bus0(0x0c, 0) { Some(s) => s, None => unreachable!() };
const DECODE_OR_MASTER: u32 = 7;
const PAGE: u32 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Claim {
    // FD0B kind 1, a=BDF, b=0.
    Pci(Slot),
    // FD0B kind 6, a=base, b=length.
    Mmio { base: u32, len: u32 },
}

impl Claim {
    /// Existing FD0B wire arguments, not a second resource broker.
    pub const fn fres_args(self) -> (u32, u32, u32) {
        match self {
            Self::Pci(slot) => (1, ((slot.device() as u32) << 3) | slot.function() as u32, 0),
            Self::Mmio { base, len } => (6, base, len),
        }
    }
}

/// Platform contract. Implemented only in host/QEMU tests in this change.
///
/// # Safety
/// While this transaction is running, the backend must serialize PCI config
/// transactions and exclude nonparticipating config writers. Claims are
/// exclusive and retained on ambiguous acquisition/release. Successful
/// aperture evidence proves the entire range is reserved for these exact
/// devices and outside RAM, ROM and chipset decodes, not merely absent from
/// a PCI census, and proves each device needs no more than one 4 KiB page.
/// A BAR write changes only the target's BAR0 config dword. No command, bridge,
/// MMIO, PM or chipset changes may be made through this backend.
pub unsafe trait BarIo {
    fn read(&mut self, slot: Slot, offset: u8) -> Option<u32>;
    fn permits_aperture(&mut self, base: u32, len: u32) -> bool;
    fn claim(&mut self, claim: Claim) -> ClaimState;
    fn release(&mut self, claim: Claim) -> bool;
    fn write_bar0(&mut self, slot: Slot, value: u32);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClaimState { Acquired, Refused, Ambiguous }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Result {
    Refused,
    // The actual requested BAR never appeared. Initial state was proved and released.
    WriteRefused,
    AssignedAndRestored,
    // Custody may be held. Do not retry/unregister/unload in this boot.
    Retain,
}

#[derive(Clone, Copy)]
struct Device { slot: Slot, id: u32, class: u32 }

const NEC_EHCI: Device = Device { slot: EHCI, id: 0x00e0_1033, class: 0x0c03_2002 };
const NEC_COMPANION: Device = Device { slot: COMPANION, id: 0x0035_1033, class: 0x0c03_1041 };
const NEC_PRIMARY: Device = Device { slot: PRIMARY, ..NEC_COMPANION };

// The addresses identify this same-machine historical rehearsal, not a
// generic allocator or proof of an available aperture.
const HISTORIC_BASE: u32 = 0xfe00_0000;

pub fn rehearse_dynabook(io: &mut impl BarIo) -> Result {
    rehearse(io, NEC_EHCI, Some((NEC_PRIMARY, NEC_COMPANION)), HISTORIC_BASE)
}

fn present(io: &mut impl BarIo, d: Device) -> bool {
    io.read(d.slot, 0) == Some(d.id) && io.read(d.slot, 8) == Some(d.class)
}

fn snapshot(io: &mut impl BarIo, d: Device) -> Option<u32> {
    if !present(io, d) || !matches!(io.read(d.slot, 0x0c), Some(h) if h & 0x007f_0000 == 0)
        || io.read(d.slot, 0x10) != Some(0)
    {
        return None;
    }
    let command = io.read(d.slot, 4)? & 0xffff;
    (command != 0xffff && command & DECODE_OR_MASTER == 0).then_some(command)
}

/// Strict bus-0 census; all reads are non-sizing. Reuse integrated range
/// rules for observed BAR and Type-1 bridge collisions, but fail closed on
/// uncertain layouts rather than falling back to a different address.
fn census_clear(io: &mut impl BarIo, base: u32, len: u32) -> Option<bool> {
    scan(|s, off| io.read(s, off), base, len)
}

/// Cold companions must have no assigned BAR. Omit only the known
/// primary OHCI page and keep all foreign ranges in both scans.
pub fn cold_windows_clear(mut read: impl FnMut(Slot, u8) -> Option<u32>) -> bool {
    let mut foreign = |s, off| {
        let value = read(s, off)?;
        if off == 0x10 && s == PRIMARY {
            return (value == 0xf7eb_f000).then_some(0);
        }
        Some(value)
    };
    scan(&mut foreign, HISTORIC_BASE, 2 * PAGE) == Some(true)
        && scan(&mut foreign, 0xf7eb_f000, PAGE) == Some(true)
}

/// Only the three *exact* decoded BAR0s already verified by the caller
/// are omitted from the foreign-window census. Never use this to allocate.
pub fn decoded_windows_clear(mut read: impl FnMut(Slot, u8) -> Option<u32>) -> bool {
    let mut foreign = |s, off| {
        let value = read(s, off)?;
        if off == 0x10 {
            let expected = match s {
                PRIMARY => Some(0xf7eb_f000),
                COMPANION => Some(HISTORIC_BASE + PAGE),
                EHCI => Some(HISTORIC_BASE),
                _ => None,
            };
            if let Some(bar) = expected { return (value == bar).then_some(0); }
        }
        Some(value)
    };
    scan(&mut foreign, HISTORIC_BASE, 2 * PAGE) == Some(true)
        && scan(&mut foreign, 0xf7eb_f000, PAGE) == Some(true)
}

fn scan(mut read: impl FnMut(Slot, u8) -> Option<u32>, base: u32, len: u32) -> Option<bool> {
    let intersects = |a: u32, b: u32| u64::from(base) <= u64::from(b)
        && u64::from(a) < u64::from(base) + u64::from(len);
    for dev in 0..32 {
        let first = Slot::bus0(dev, 0)?;
        match read(first, 0)? as u16 {
            0xffff => continue,
            0 => return None,
            _ => (),
        }
        let header = read(first, 0x0c)?;
        if header == u32::MAX { return None; }
        let functions = if header & 0x0080_0000 != 0 { 8 } else { 1 };
        for f in 0..functions {
            let slot = Slot::bus0(dev, f)?;
            let id = read(slot, 0)?;
            match id as u16 {
                0xffff => continue,
                0 => return None,
                _ => (),
            }
            let class = read(slot, 8)?;
            let header = read(slot, 0x0c)?;
            if class == u32::MAX || header == u32::MAX { return None; }
            if is_host_bridge(class) {
                // As in the integrated census: chipset registers, not
                // endpoint BARs. These decodes need separate platform proof.
                continue;
            }
            let layout = (header >> 16) & 0x7f;
            let (bar_count, rom) = match layout {
                0 => (6, Some(0x30)),
                1 => {
                    let mem = read(slot, 0x20)?;
                    let pref = read(slot, 0x24)?;
                    if mem == u32::MAX || pref == u32::MAX { return None; }
                    if pci_bridge_window_blocks(mem, base, len) { return Some(false); }
                    let pref_enabled = (pref & 0xfff0) << 16
                        <= (pref & 0xfff0_0000) | 0x000f_ffff;
                    let ty = pref & 0x000f_000f;
                    if ty != 0 && ty != 0x0001_0001 { return None; }
                    // A split below/above-4G window cannot be checked by the
                    // integrated 32-bit comparator; conservatively refuse it.
                    if pref_enabled && ty != 0
                        && (read(slot, 0x28)? != 0 || read(slot, 0x2c)? != 0)
                    { return None; }
                    if pci_bridge_window_blocks(pref, base, len) { return Some(false); }
                    (2, Some(0x38))
                }
                2 => {
                    for (bo, lo) in [(0x1c, 0x20), (0x24, 0x28)] {
                        let a = read(slot, bo)?;
                        let b = read(slot, lo)?;
                        if a == u32::MAX || b == u32::MAX { return None; }
                        let (a, b) = (a & !0xfff, b | 0xfff);
                        if a <= b && intersects(a, b) { return Some(false); }
                    }
                    (1, None)
                }
                _ => return None,
            };
            if let Some(rom) = rom {
                let val = read(slot, rom)?;
                if val == u32::MAX { return None; }
                // Bit 0 enables decode; use the common conservative extent.
                if val & 1 != 0 && bar_blocks_window(0, val & !0x7ff, base, len) {
                    return Some(false);
                }
            }
            let mut i = 0;
            while i < bar_count {
                let raw = read(slot, 0x10 + i * 4)?;
                i += 1;
                if raw == u32::MAX { return None; }
                if raw & 1 != 0 { continue; }
                let memory = raw & !0xf;
                match raw & 6 {
                    0 => (),
                    4 => {
                        if i >= bar_count { return None; }
                        let hi = read(slot, 0x10 + i * 4)?;
                        i += 1;
                        if hi != 0 {
                            // A valid power-of-two BAR is aligned to its
                            // size; a base above 4 GiB cannot decode below it.
                            continue;
                        }
                        if memory == 0 && raw != 0 {
                            // This could be an unassigned BAR or a valid
                            // 4 GiB aperture starting at zero. No sizing.
                            return None;
                        }
                    }
                    _ => return None,
                }
                // The integrated helper has 4 KiB special-cases for USB
                // and Toshiba SD classes. Do not apply those to unknown
                // endpoints (e.g. xHCI can expose a substantially larger
                // aperture). Only confirmed NEC BAR0 may use that bound.
                let proven_nec_bar = layout == 0 && (raw & 6) == 0 && i == 1
                    && matches!((id, class), (0x0035_1033, 0x0c03_1041) | (0x00e0_1033, 0x0c03_2002));
                if memory != 0 && bar_blocks_window(if proven_nec_bar { class } else { 0 }, memory, base, len) {
                    return Some(false);
                }
            }
        }
    }
    Some(true)
}

fn release(io: &mut impl BarIo, claims: &[Claim], result: Result) -> Result {
    for &claim in claims.iter().rev() {
        if !io.release(claim) { return Result::Retain; }
    }
    result
}

fn exact_bar_state(io: &mut impl BarIo, d: Device, command: u32, bar: u32) -> bool {
    present(io, d) && io.read(d.slot, 4).map(|n| n & 0xffff) == Some(command)
        && io.read(d.slot, 0x10) == Some(bar)
}

// None for an unknown/changing profile; a standalone emulator has no siblings.
fn sibling_snapshot(
    io: &mut impl BarIo,
    siblings: Option<(Device, Device)>,
) -> Option<(u32, u32, u32)> {
    let Some((primary, companion)) = siblings else { return Some((0, 0, 0)); };
    if !present(io, primary)
        || !matches!(io.read(primary.slot, 0x0c), Some(h) if h & 0x00ff_0000 == 0x0080_0000)
    {
        return None;
    }
    let command = io.read(primary.slot, 4)? & 0xffff;
    let bar = io.read(primary.slot, 0x10)?;
    if command == 0xffff || bar == u32::MAX { return None; }
    Some((command, bar, snapshot(io, companion)?))
}

fn rehearse<I: BarIo>(io: &mut I, d: Device, siblings: Option<(Device, Device)>, base: u32) -> Result {
    let bytes = if siblings.is_some() { 2 * PAGE } else { PAGE };
    if base == 0 || base & (PAGE - 1) != 0 || base.checked_add(bytes).is_none()
        || !io.permits_aperture(base, bytes)
    {
        return Result::Refused;
    }
    let Some(command) = snapshot(io, d) else { return Result::Refused; };
    let Some(sibling_state) = sibling_snapshot(io, siblings) else { return Result::Refused; };
    if census_clear(io, base, bytes) != Some(true) {
        return Result::Refused;
    }

    let claims = [Claim::Pci(d.slot),
        Claim::Pci(siblings.map_or(d.slot, |(_, companion)| companion.slot)),
        Claim::Mmio { base, len: bytes }];
    let mut held = [claims[0]; 3];
    let mut count = 0;
    for (i, claim) in claims.into_iter().enumerate() {
        if i == 1 && siblings.is_none() { continue; }
        match io.claim(claim) {
            ClaimState::Refused => return release(io, &held[..count], Result::Refused),
            ClaimState::Ambiguous => return Result::Retain,
            ClaimState::Acquired => { held[count] = claim; count += 1; }
        }
    }
    let held = &held[..count];
    if !io.permits_aperture(base, bytes) || snapshot(io, d) != Some(command)
        || sibling_snapshot(io, siblings) != Some(sibling_state) || census_clear(io, base, bytes) != Some(true)
    {
        return release(io, held, Result::Refused);
    }

    io.write_bar0(d.slot, base);
    if exact_bar_state(io, d, command, base) {
        if sibling_snapshot(io, siblings) != Some(sibling_state) { return Result::Retain; }
        io.write_bar0(d.slot, 0);
        if !exact_bar_state(io, d, command, 0)
            || sibling_snapshot(io, siblings) != Some(sibling_state)
        {
            return Result::Retain;
        }
        return release(io, held, Result::AssignedAndRestored);
    }
    // An ignored write can be released if the original 0 is still provable.
    // Any unexpected nonzero BAR or command/identity drift keeps custody:
    // a blind rollback could write a different PCI function's BAR.
    if exact_bar_state(io, d, command, 0) && sibling_snapshot(io, siblings) == Some(sibling_state) {
        return release(io, held, Result::WriteRefused);
    }
    Result::Retain
}

/// Cold boot rehearsal for both disabled functions. Decode remains off
/// throughout. No adapter here can enable PCI mastering or write MMIO.
pub fn rehearse_dynabook_pair<I: BarIo>(io: &mut I) -> Result {
    let base = HISTORIC_BASE;
    let len = 2 * PAGE;
    let siblings = Some((NEC_PRIMARY, NEC_COMPANION));
    let Some(ehci_cmd) = snapshot(io, NEC_EHCI) else { return Result::Refused; };
    let Some(initial @ (primary_cmd, primary_bar, secondary_cmd)) =
        sibling_snapshot(io, siblings) else { return Result::Refused; };
    if !matches!(primary_cmd & DECODE_OR_MASTER, 0 | 2) || primary_bar != 0xf7eb_f000
        || !io.permits_aperture(base, len) || census_clear(io, base, len) != Some(true)
    {
        return Result::Refused;
    }
    let held = [
        Claim::Pci(PRIMARY), Claim::Pci(COMPANION), Claim::Pci(EHCI),
        Claim::Mmio { base: primary_bar, len: PAGE }, Claim::Mmio { base, len },
    ];
    for (i, &claim) in held.iter().enumerate() {
        match io.claim(claim) {
            ClaimState::Acquired => (),
            ClaimState::Refused => return release(io, &held[..i], Result::Refused),
            ClaimState::Ambiguous => return Result::Retain,
        }
    }
    if !io.permits_aperture(base, len) || census_clear(io, base, len) != Some(true)
        || sibling_snapshot(io, siblings) != Some(initial) || snapshot(io, NEC_EHCI) != Some(ehci_cmd)
    {
        return release(io, &held, Result::Refused);
    }

    // Sample once per transition. An uncertain read is not an ignored write.
    let state = |io: &mut I| {
        if !exact_bar_state(io, NEC_PRIMARY, primary_cmd, primary_bar)
            || !present(io, NEC_COMPANION) || !present(io, NEC_EHCI)
            || io.read(COMPANION, 4)? & 0xffff != secondary_cmd
            || io.read(EHCI, 4)? & 0xffff != ehci_cmd
        {
            return None;
        }
        Some((io.read(COMPANION, 0x10)?, io.read(EHCI, 0x10)?))
    };
    let one = Some((base + PAGE, 0));
    io.write_bar0(COMPANION, base + PAGE);
    match state(io) {
        Some((0, 0)) => return release(io, &held, Result::WriteRefused),
        s if s == one => (),
        _ => return Result::Retain,
    }
    io.write_bar0(EHCI, base);
    let result = match state(io) {
        s if s == Some((base + PAGE, base)) => {
            io.write_bar0(EHCI, 0);
            if state(io) != one { return Result::Retain; }
            Result::AssignedAndRestored
        }
        s if s == one => Result::WriteRefused,
        _ => return Result::Retain,
    };
    io.write_bar0(COMPANION, 0);
    if state(io) != Some((0, 0)) { return Result::Retain; }
    release(io, &held, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Debug, Eq, PartialEq)]
    enum Event { Claim(Claim), Write(Slot, u32), Release(Claim) }

    struct Fixture {
        cfg: BTreeMap<(u8, u8, u8), u32>,
        trace: Vec<Event>,
        aperture: bool,
        claim_error: Option<(Claim, ClaimState)>,
        refuse_release: Option<Claim>,
        mutate_after_claim: Option<(Slot, u8, u32)>,
        write: Option<u32>,
        ignore_restore: bool,
        ignore_second: bool,
    }

    const PAIR: Claim = Claim::Mmio { base: HISTORIC_BASE, len: 8192 };

    impl Fixture {
        fn new() -> Self {
            let mut f = Self {
                cfg: BTreeMap::new(), trace: Vec::new(), aperture: true, claim_error: None,
                refuse_release: None, mutate_after_claim: None, write: None, ignore_restore: false, ignore_second: false,
            };
            for (d, hdr) in [(NEC_PRIMARY, 0x80), (NEC_COMPANION, 0), (NEC_EHCI, 0)] {
                f.put(d.slot, 0, d.id);
                f.put(d.slot, 8, d.class);
                f.put(d.slot, 0x0c, hdr << 16);
            }
            f.put(PRIMARY, 0x10, 0xf7eb_f000);
            f.put(PRIMARY, 4, 6);
            f
        }
        fn put(&mut self, s: Slot, off: u8, v: u32) {
            self.cfg.insert((s.device(), s.function(), off), v);
        }
        fn device(&mut self, layout: u32, class: u32) -> Slot {
            let s = Slot::bus0(7, 0).unwrap();
            self.put(s, 0, 0x5678_1234);
            self.put(s, 8, class);
            self.put(s, 0x0c, layout << 16);
            s
        }
    }

    unsafe impl BarIo for Fixture {
        fn read(&mut self, s: Slot, off: u8) -> Option<u32> {
            Some(*self.cfg.get(&(s.device(), s.function(), off)).unwrap_or(
                if off == 0 { &u32::MAX } else { &0 }))
        }
        fn permits_aperture(&mut self, base: u32, len: u32) -> bool {
            self.aperture && (base, len) == (HISTORIC_BASE, 8192)
        }
        fn claim(&mut self, claim: Claim) -> ClaimState {
            self.trace.push(Event::Claim(claim));
            if claim == PAIR && let Some((s, off, val)) = self.mutate_after_claim {
                self.put(s, off, val);
            }
            self.claim_error.filter(|(c, _)| *c == claim).map_or(ClaimState::Acquired, |(_, r)| r)
        }
        fn release(&mut self, claim: Claim) -> bool {
            self.trace.push(Event::Release(claim));
            self.refuse_release != Some(claim)
        }
        fn write_bar0(&mut self, s: Slot, bar: u32) {
            self.trace.push(Event::Write(s, bar));
            if self.ignore_second && s == EHCI && bar != 0 { return; }
            if bar != 0 { self.put(s, 0x10, self.write.unwrap_or(bar)); }
            else if !self.ignore_restore { self.put(s, 0x10, bar); }
        }
    }

    #[test]
    fn pair_rejects_prior_sd_assignment_and_alternate_firmware_layout() {
        let mut f = cold_pair();
        let sd = Slot::bus0(0x12, 0).unwrap();
        f.put(sd, 0, 0x0805_1179);
        f.put(sd, 8, 0x0880_0003);
        f.put(sd, 0x10, HISTORIC_BASE);
        assert_eq!(rehearse_dynabook_pair(&mut f), Result::Refused);
        assert!(f.trace.is_empty());

        let mut f = cold_pair();
        for (slot, bar) in [(PRIMARY, 0xf7eb_f000), (COMPANION, 0xf7eb_e000), (EHCI, 0xf7eb_df00)] {
            f.put(slot, 4, 6);
            f.put(slot, 0x10, bar);
        }
        assert_eq!(rehearse_dynabook_pair(&mut f), Result::Refused);
        assert!(f.trace.is_empty());
    }

    #[test]
    fn decoded_census_omits_only_the_three_exact_pages() {
        let mut f = cold_pair();
        f.put(COMPANION, 0x10, HISTORIC_BASE + PAGE);
        f.put(EHCI, 0x10, HISTORIC_BASE);
        assert!(decoded_windows_clear(|s, o| f.read(s, o)));
        let other = f.device(0, 0x0200_0000);
        for bar in [0xf7eb_f000, HISTORIC_BASE, HISTORIC_BASE + PAGE] {
            f.put(other, 0x10, bar);
            assert!(!decoded_windows_clear(|s, o| f.read(s, o)));
        }
        f.put(other, 0x10, 0);
        f.put(COMPANION, 0x10, 0);
        assert!(!decoded_windows_clear(|s, o| f.read(s, o)));
    }

    #[test]
    fn cold_rechecks_both_foreign_windows_including_sd() {
        let mut f = cold_pair();
        assert!(cold_windows_clear(|s, o| f.read(s, o)));
        let sd = f.device(0, 0x0880_0003);
        for b in [HISTORIC_BASE, HISTORIC_BASE + PAGE, 0xf7eb_f000] {
            f.put(sd, 0x10, b);
            assert!(!cold_windows_clear(|s, o| f.read(s, o)));
        }
    }

    fn cold_pair() -> Fixture {
        let mut f = Fixture::new();
        f.put(PRIMARY, 4, 2);
        f
    }

    #[test]
    fn pair_assigns_companion_first_then_restores_in_reverse() {
        let mut f = cold_pair();
        assert_eq!(rehearse_dynabook_pair(&mut f), Result::AssignedAndRestored);
        assert_eq!(f.trace[5..9], [
            Event::Write(COMPANION, HISTORIC_BASE + PAGE), Event::Write(EHCI, HISTORIC_BASE),
            Event::Write(EHCI, 0), Event::Write(COMPANION, 0),
        ]);
        assert_eq!(f.trace.len(), 14);
        assert_eq!(f.trace.last(), Some(&Event::Release(Claim::Pci(PRIMARY))));
        assert_eq!(f.read(COMPANION, 0x10), Some(0));
        assert_eq!(f.read(EHCI, 0x10), Some(0));
    }

    #[test]
    fn pair_refuses_active_primary_overlap_and_drift() {
        let mut active = Fixture::new();
        assert_eq!(rehearse_dynabook_pair(&mut active), Result::Refused);
        assert!(active.trace.is_empty());
        let mut f = cold_pair();
        let other = f.device(0, 0x0200_0000);
        f.mutate_after_claim = Some((other, 0x10, HISTORIC_BASE + PAGE));
        assert_eq!(rehearse_dynabook_pair(&mut f), Result::Refused);
        assert!(!f.trace.iter().any(|e| matches!(e, Event::Write(..))));
    }

    #[test]
    fn pair_recovers_ignored_second_write_but_retains_on_uncertain_restore() {
        let mut f = cold_pair();
        f.ignore_second = true;
        assert_eq!(rehearse_dynabook_pair(&mut f), Result::WriteRefused);
        assert_eq!(f.read(COMPANION, 0x10), Some(0));
        assert_eq!(f.trace.last(), Some(&Event::Release(Claim::Pci(PRIMARY))));
        let mut f = cold_pair();
        f.ignore_restore = true;
        assert_eq!(rehearse_dynabook_pair(&mut f), Result::Retain);
        assert_eq!(f.trace.last(), Some(&Event::Write(EHCI, 0)));
        assert!(!f.trace.iter().any(|e| matches!(e, Event::Release(_))));
    }

    #[test]
    fn claims_exact_custody_then_writes_only_ehci_and_restores_before_release() {
        assert_eq!(Claim::Pci(EHCI).fres_args(), (1, 0x62, 0));
        assert_eq!(Claim::Pci(COMPANION).fres_args(), (1, 0x61, 0));
        assert_eq!(PAIR.fres_args(), (6, HISTORIC_BASE, 8192));
        let mut f = Fixture::new();
        assert_eq!(rehearse_dynabook(&mut f), Result::AssignedAndRestored);
        assert_eq!(f.trace, [
            Event::Claim(Claim::Pci(EHCI)), Event::Claim(Claim::Pci(COMPANION)), Event::Claim(PAIR),
            Event::Write(EHCI, HISTORIC_BASE), Event::Write(EHCI, 0), Event::Release(PAIR),
            Event::Release(Claim::Pci(COMPANION)), Event::Release(Claim::Pci(EHCI)),
        ]);
    }

    #[test]
    fn rejects_unproven_aperture_or_mismatched_target_before_claims() {
        let mut f = Fixture::new();
        f.aperture = false;
        assert_eq!(rehearse_dynabook(&mut f), Result::Refused);
        assert!(f.trace.is_empty());
        for (slot, off, val) in [
            (EHCI, 0, 0x24cd_8086), (EHCI, 8, 0x0c03_2001), (EHCI, 0x10, 0xf7eb_df00),
            (EHCI, 4, 4), (EHCI, 4, 2), (EHCI, 4, 1), (COMPANION, 4, 6),
            (COMPANION, 0x10, 0xf7eb_e000), (PRIMARY, 0x0c, 0), (COMPANION, 0, 0xffff_ffff),
        ] {
            let mut f = Fixture::new();
            f.put(slot, off, val);
            assert_eq!(rehearse_dynabook(&mut f), Result::Refused, "{slot:?} @{off:x}");
            assert!(f.trace.is_empty());
        }
    }

    #[test]
    fn rejects_bar_rom_forwarding_and_uncertainty_for_either_page() {
        for (layout, class, registers) in [
            (0, 0x0c03_3000, &[(0x10, 0xfe00_1000)][..]),
            (0, 0x0300_0000, &[(0x30, 0xfe00_0001)][..]),
            (1, 0x0604_0000, &[(0x20, 0xfe00_fe00)][..]),
            (1, 0x0604_0000, &[(0x24, 0xfe00_fe00)][..]),
            (1, 0x0604_0000, &[(0x24, 0xfe01_fe01), (0x28, 1)][..]),
            (2, 0x0607_0000, &[(0x1c, 0xfe00_1000), (0x20, 0xfe00_1000)][..]),
            (2, 0x0607_0000, &[(0x24, 0xfe00_0000), (0x28, 0xfe00_0000)][..]),
            (0, 0x0100_0000, &[(0x24, 0x0000_0004)][..]),
            (3, 0x0100_0000, &[][..]),
        ] {
            let mut f = Fixture::new();
            let s = f.device(layout, class);
            for &(o, v) in registers { f.put(s, o, v); }
            assert_eq!(rehearse_dynabook(&mut f), Result::Refused);
            assert!(f.trace.is_empty());
        }
    }

    #[test]
    fn changing_census_after_claim_refuses_without_writing_and_releases() {
        let mut f = Fixture::new();
        let s = f.device(0, 0x0200_0000);
        f.mutate_after_claim = Some((s, 0x10, HISTORIC_BASE + PAGE));
        assert_eq!(rehearse_dynabook(&mut f), Result::Refused);
        assert_eq!(f.trace, [
            Event::Claim(Claim::Pci(EHCI)), Event::Claim(Claim::Pci(COMPANION)), Event::Claim(PAIR),
            Event::Release(PAIR), Event::Release(Claim::Pci(COMPANION)), Event::Release(Claim::Pci(EHCI)),
        ]);
    }

    #[test]
    fn refused_or_ambiguous_broker_claim_and_release_handled_distinctly() {
        for state in [ClaimState::Refused, ClaimState::Ambiguous] {
            let mut f = Fixture::new();
            f.claim_error = Some((PAIR, state));
            let result = rehearse_dynabook(&mut f);
            assert_eq!(result, if state == ClaimState::Ambiguous { Result::Retain } else { Result::Refused });
            assert!(!f.trace.iter().any(|ev| matches!(ev, Event::Write(..))));
            assert_eq!(f.trace.last(), Some(&if state == ClaimState::Ambiguous {
                Event::Claim(PAIR)
            } else { Event::Release(Claim::Pci(EHCI)) }));
        }
        let mut f = Fixture::new();
        f.refuse_release = Some(PAIR);
        assert_eq!(rehearse_dynabook(&mut f), Result::Retain);
        assert_eq!(f.trace.last(), Some(&Event::Release(PAIR)));
    }

    #[test]
    fn ignored_assignment_safe_to_release_but_bad_readback_or_restore_retains() {
        let mut f = Fixture::new();
        f.write = Some(0);
        assert_eq!(rehearse_dynabook(&mut f), Result::WriteRefused);
        assert_eq!(f.trace.last(), Some(&Event::Release(Claim::Pci(EHCI))));
        f = Fixture::new();
        f.write = Some(HISTORIC_BASE + PAGE);
        assert_eq!(rehearse_dynabook(&mut f), Result::Retain);
        assert_eq!(f.trace.last(), Some(&Event::Write(EHCI, HISTORIC_BASE)));
        f = Fixture::new();
        f.ignore_restore = true;
        assert_eq!(rehearse_dynabook(&mut f), Result::Retain);
        assert_eq!(f.trace.last(), Some(&Event::Write(EHCI, 0)));
    }
}

#[cfg(test)]
mod qtest {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    };

    const SLOT: Slot = match Slot::bus0(4, 0) { Some(s) => s, None => unreachable!() };
    // A synthetic address in this otherwise empty, CPU-paused QEMU model;
    // neither of the captive laptop's historic addresses is used here.
    const BASE: u32 = 0xec00_0000;
    const PCI: Claim = Claim::Pci(SLOT);
    const MMIO: Claim = Claim::Mmio { base: BASE, len: PAGE };

    struct Qemu {
        child: Child,
        input: ChildStdin,
        output: BufReader<ChildStdout>,
        held: Vec<Claim>,
        writes: Vec<u32>,
    }

    impl Drop for Qemu {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Qemu {
        fn start() -> Self {
            let mut child = Command::new("qemu-system-i386").args([
                "-machine", "pc", "-nodefaults", "-nic", "none", "-display", "none",
                "-monitor", "none", "-serial", "none", "-S", "-m", "64",
                "-device", "usb-ehci,addr=4", "-qtest", "stdio", "-qtest-log", "/dev/null",
            ]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let input = child.stdin.take().unwrap();
            let output = BufReader::new(child.stdout.take().unwrap());
            Qemu { child, input, output, held: Vec::new(), writes: Vec::new() }
        }
        fn request(&mut self, command: &str) -> u32 {
            writeln!(self.input, "{command}").unwrap();
            self.input.flush().unwrap();
            let mut line = String::new();
            self.output.read_line(&mut line).unwrap();
            let mut fields = line.split_whitespace();
            assert_eq!(fields.next(), Some("OK"), "{command} -> {line:?}");
            fields.next().map_or(0, |v| u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap())
        }
        fn select(&mut self, slot: Slot, offset: u8) {
            let a = 0x8000_0000 | (u32::from(slot.device()) << 11)
                | (u32::from(slot.function()) << 8) | u32::from(offset);
            self.request(&format!("outl 0xcf8 {a:#x}"));
        }
    }

    // All config cycles terminate at QTest in a guest with no running CPU.
    // The MMIO and PCI claims exercise order only, not the real FD0B service.
    unsafe impl BarIo for Qemu {
        fn read(&mut self, slot: Slot, offset: u8) -> Option<u32> {
            self.select(slot, offset);
            Some(self.request("inl 0xcfc"))
        }
        fn permits_aperture(&mut self, base: u32, len: u32) -> bool {
            (base, len) == (BASE, PAGE)
        }
        fn claim(&mut self, claim: Claim) -> ClaimState {
            assert!(match claim { PCI => self.held.is_empty(), MMIO => self.held == [PCI], _ => false });
            self.held.push(claim);
            ClaimState::Acquired
        }
        fn release(&mut self, claim: Claim) -> bool {
            assert_eq!(self.held.pop(), Some(claim));
            assert_eq!(self.read(SLOT, 0x10), Some(0));
            true
        }
        fn write_bar0(&mut self, slot: Slot, value: u32) {
            assert_eq!(slot, SLOT);
            assert_eq!(self.held, [PCI, MMIO]);
            assert_eq!(self.read(slot, 4).unwrap() & DECODE_OR_MASTER, 0);
            assert!(value == BASE || value == 0);
            self.select(slot, 0x10);
            self.request(&format!("outl 0xcfc {value:#x}"));
            self.writes.push(value);
        }
    }

    #[test]
    #[ignore = "requires QEMU; run scripts/test-ehci-bar-qtest.sh"]
    fn cold_bar_assigns_and_restores_without_decode() {
        let mut io = Qemu::start();
        let d = Device { slot: SLOT, id: 0x24cd_8086, class: 0x0c03_2010 };
        let command = io.read(SLOT, 4).unwrap() & 0xffff;
        assert_eq!(io.read(SLOT, 0x10), Some(0));
        assert_eq!(rehearse(&mut io, d, None, BASE), Result::AssignedAndRestored);
        assert_eq!(io.writes, [BASE, 0]);
        assert!(io.held.is_empty());
        assert_eq!(io.read(SLOT, 4).unwrap() & 0xffff, command);
        assert_eq!(io.read(SLOT, 0x10), Some(0));
        eprintln!("QTest EHCI BAR0 0 -> {BASE:#010x} -> 0; PCI COMMAND={command:#06x} unchanged");
    }
}
