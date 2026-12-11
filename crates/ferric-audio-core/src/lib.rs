// SPDX-License-Identifier: GPL-2.0-only
//! Read-only inputs for a future standalone ALi M5451 preparation adapter.
//! No PCI, port I/O, DMA, PIC or changes to the existing integrated driver.
#![no_std]

#[cfg(feature = "offline-codec")]
pub mod cold_start;
#[cfg(feature = "offline-codec")]
pub mod codec;
#[cfg(feature = "offline-codec")]
pub mod setup_gate;

/// Known pre-routed Toshiba M5451 rev 01 PCI config 0x44 shapes.
/// Match only the fields changed by the integrated initializer; preserve
/// the high and middle bytes. The caller must establish identity and idle.
pub fn option1_audio_legacy_config(prior: u32) -> Option<u32> {
    match prior & 0x00ff_00ff {
        0x000a_0000 | 0x0008_00aa => Some((prior & 0xff00_ff00) | 0x0008_00aa),
        _ => None,
    }
}

/// Pulse only M5451 config 44h bit 18. Bit 19 is already set in
/// both admitted baseline shapes. Caller must own and validate the function.
pub fn option1_local_audio_reset(
    before: u32,
    mut read: impl FnMut() -> Option<u32>,
    mut write: impl FnMut(u32, u32) -> bool,
    mut delay: impl FnMut(u32) -> bool,
) -> bool {
    const RESET: u32 = 0x0004_0000;
    if option1_audio_legacy_config(before).is_none() || !delay(50) ||
        read() != Some(before)
    { return false; }
    let asserted = before | RESET;
    if !write(before, asserted) { return false; }
    let held = delay(500);
    // Release the exact asserted state even when the hold clock failed.
    // Do not overwrite any unrelated bit if the readback drifted.
    if read() != Some(asserted) || !write(asserted, before) { return false; }
    let recovered = delay(5_000);
    held && recovered && read() == Some(before)
}

#[cfg(test)]
mod option1_legacy_tests {
    use super::option1_audio_legacy_config as plan;

    #[test]
    fn known_boot_and_initialized_preserve_unowned_fields() {
        assert_eq!(plan(0xe20a_0000), Some(0xe208_00aa));
        assert_eq!(plan(0xe20a_7b00), Some(0xe208_7baa));
        assert_eq!(plan(0xe208_00aa), Some(0xe208_00aa));
    }

    #[test]
    fn audio_reset_deasserts_even_when_hold_clock_fails() {
        use core::cell::{Cell, RefCell};
        use super::option1_local_audio_reset;
        let base = 0xe20a_0000;
        for hold_ok in [true, false] {
            let val = Cell::new(base);
            let writes = RefCell::new([0; 2]);
            let count = Cell::new(0usize);
            let result = option1_local_audio_reset(base, || Some(val.get()), |expected, next| {
                assert_eq!(val.get(), expected);
                writes.borrow_mut()[count.get()] = next;
                count.set(count.get() + 1);
                val.set(next);
                true
            }, |us| us != 500 || hold_ok);
            assert_eq!(result, hold_ok);
            assert_eq!(*writes.borrow(), [base | 0x0004_0000, base]);
        }
    }

    #[test]
    fn audio_reset_refuses_unknown_and_reports_no_clock_before_writing() {
        use super::option1_local_audio_reset;
        assert!(!option1_local_audio_reset(0, || panic!(), |_, _| panic!(), |_| panic!()));
        assert!(!option1_local_audio_reset(0xe20a_0000, || panic!(), |_, _| panic!(), |_| false));
    }

    #[test]
    fn audio_reset_does_not_clobber_drifted_readback() {
        use core::cell::Cell;
        use super::option1_local_audio_reset;
        let before = 0xe20a_0000;
        let val = Cell::new(before);
        assert!(!option1_local_audio_reset(before, || Some(val.get()), |_, next| {
            assert_eq!(next, 0xe20e_0000);
            val.set(next | 1);
            true
        }, |_| true));
    }

    #[test]
    fn refuses_open_bus_unexpected_fields_and_reset_asserted() {
        for prior in [u32::MAX, 0, 0xe20a_0001, 0xe20c_0000, 0xe208_0055] {
            assert_eq!(plan(prior), None);
        }
    }
}

const HEADER: usize = 32;
const ENTRY: usize = 16;
const MAX_TABLE: usize = 4096;
const M1533: (u16, u16) = (0x10b9, 0x1533);
const IRQ11_ROUTE: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PirLocation {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteRefusal {
    NoTable,
    BadTable,
    WrongRouter,
    MissingEndpoint,
    AmbiguousEndpoint,
    UnsupportedLink,
    IrqUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Irq11Plan {
    pub router_register: u8,
    shift: u32,
}

impl Irq11Plan {
    /// Starting bit of the aligned router dword's four-bit selector.
    pub const fn selector_shift(self) -> u32 { self.shift }

    /// Merge the IRQ select into the one aligned dword, preserving every
    /// other route and all unrelated bits. This is not a permission to write.
    pub fn replace_route(self, prior: u32) -> u32 {
        (prior & !(0xf << self.shift)) | (IRQ11_ROUTE << self.shift)
    }
}

/// Inspect a caller-supplied BIOS F-segment dump. No speculative writes or
/// fallback route are permitted. The caller has to establish the router and
/// actual audio PCI coordinates from the same boot, not accept an arbitrary
/// PCI address from the firmware dump. `interrupt_pin` is PCI's 1-based
/// Interrupt Pin value (1=INTA through 4=INTD).
pub fn irq11_plan(
    f_segment: &[u8],
    router: PirLocation,
    audio: PirLocation,
    interrupt_pin: u8,
) -> Result<Irq11Plan, RouteRefusal> {
    let mut table = None;
    // Offset 0 must correspond to physical 0xF0000, and no bytes after
    // this real-mode segment may enter the search.
    for off in (0..f_segment.len().min(65536)).step_by(16) {
        if f_segment.get(off..off + 4) != Some(b"$PIR") {
            continue;
        }
        let hdr = f_segment.get(off..off + HEADER).ok_or(RouteRefusal::BadTable)?;
        let version = le16(hdr, 4);
        let size = usize::from(le16(hdr, 6));
        if version != 0x0100 || !(HEADER..=MAX_TABLE).contains(&size)
            || (size - HEADER) % ENTRY != 0 || off + size > 65536
        {
            return Err(RouteRefusal::BadTable);
        }
        let candidate = f_segment.get(off..off + size).ok_or(RouteRefusal::BadTable)?;
        if candidate.iter().copied().fold(0u8, u8::wrapping_add) != 0 || table.is_some() {
            return Err(RouteRefusal::BadTable);
        }
        table = Some(candidate);
        // The first valid candidate occupies this address range. Nested
        // signatures are rejected by the same duplicate check.
    }
    let table = table.ok_or(RouteRefusal::NoTable)?;
    if router.device >= 32 || router.function >= 8 || table[8] != router.bus
        || table[9] != router.device << 3 | router.function
        || (le16(table, 12), le16(table, 14)) != M1533
    {
        return Err(RouteRefusal::WrongRouter);
    }
    if audio.device >= 32 || audio.function >= 8 || !(1..=4).contains(&interrupt_pin) {
        return Err(RouteRefusal::MissingEndpoint);
    }
    let mut route = None;
    for entry in table[HEADER..].chunks_exact(ENTRY) {
        // Entries apply to a slot; Interrupt Pin comes from the specific function.
        if entry[0] != audio.bus || entry[1] >> 3 != audio.device {
            continue;
        }
        if route.is_some() {
            return Err(RouteRefusal::AmbiguousEndpoint);
        }
        let pin = 2 + usize::from(interrupt_pin - 1) * 3;
        route = Some((entry[pin], le16(entry, pin + 1)));
    }
    let (link, mask) = route.ok_or(RouteRefusal::MissingEndpoint)?;
    if mask & (1 << 11) == 0 {
        return Err(RouteRefusal::IrqUnavailable);
    }
    if !(1..=16).contains(&link) {
        return Err(RouteRefusal::UnsupportedLink);
    }
    // ALi M1533 indexed PIRQ mapping: bytes 0x48..0x4f, four per
    // aligned dword, two four-bit interrupt selectors in each byte.
    let nr = link - 1;
    let register = 0x48 + (nr >> 1);
    Ok(Irq11Plan { router_register: register & 0xfc, shift: u32::from(nr & 7) * 4 })
}

fn le16(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROUTER: PirLocation = PirLocation { bus: 0, device: 7, function: 0 };
    const AUDIO: PirLocation = PirLocation { bus: 0, device: 6, function: 0 };

    fn sample(link: u8, mask: u16) -> [u8; 64] {
        let mut a = [0u8; 64];
        a[0..4].copy_from_slice(b"$PIR");
        a[4..6].copy_from_slice(&0x0100u16.to_le_bytes());
        a[6] = 64;
        a[9] = ROUTER.device << 3;
        a[12..14].copy_from_slice(&M1533.0.to_le_bytes());
        a[14..16].copy_from_slice(&M1533.1.to_le_bytes());
        a[33] = AUDIO.device << 3;
        a[34] = link;
        a[35..37].copy_from_slice(&mask.to_le_bytes());
        a[37] = 2; // INTB is deliberately different from INTA.
        a[38..40].copy_from_slice(&0x0800u16.to_le_bytes());
        a[49] = 8 << 3;
        seal(&mut a);
        a
    }
    fn seal(a: &mut [u8]) {
        a[31] = 0;
        a[31] = 0u8.wrapping_sub(a.iter().copied().fold(0u8, u8::wrapping_add));
    }

    #[test]
    fn every_indexed_link_edits_only_one_nibble() {
        for link in 1..=16u8 {
            let p = irq11_plan(&sample(link, 1 << 11), ROUTER, AUDIO, 1).unwrap();
            let shift = 4 * u32::from((link - 1) % 8);
            assert_eq!(p.router_register, if link <= 8 { 0x48 } else { 0x4c });
            assert_eq!(p.replace_route(0x1234_5678), (0x1234_5678 & !(0xf << shift)) | (9 << shift));
        }
    }
    #[test]
    fn uses_exact_pin_and_requires_irq11() {
        let a = sample(9, 1 << 10);
        assert_eq!(irq11_plan(&a, ROUTER, AUDIO, 1), Err(RouteRefusal::IrqUnavailable));
        assert_eq!(irq11_plan(&a, ROUTER, AUDIO, 2).unwrap().replace_route(0), 0x90);
        assert_eq!(irq11_plan(&a, ROUTER, AUDIO, 0), Err(RouteRefusal::MissingEndpoint));
    }
    #[test]
    fn refuses_unsupported_legacy_fallback_and_unidentified_router() {
        for link in [0, 17, 0x74, 0xff] {
            assert_eq!(irq11_plan(&sample(link, 0x0800), ROUTER, AUDIO, 1), Err(RouteRefusal::UnsupportedLink));
        }
        let a = sample(1, 0x0800);
        assert_eq!(irq11_plan(&a, PirLocation { device: 2, ..ROUTER }, AUDIO, 1), Err(RouteRefusal::WrongRouter));
    }
    #[test]
    fn requires_unambiguous_endpoint_and_table() {
        let mut a = sample(1, 0x0800);
        a[49] = AUDIO.device << 3;
        seal(&mut a);
        assert_eq!(irq11_plan(&a, ROUTER, AUDIO, 1), Err(RouteRefusal::AmbiguousEndpoint));
        let a = sample(1, 0x0800);
        let mut b = [0; 128];
        b[..64].copy_from_slice(&a);
        b[64..].copy_from_slice(&a);
        assert_eq!(irq11_plan(&b, ROUTER, AUDIO, 1), Err(RouteRefusal::BadTable));
    }
    #[test]
    fn checksum_geometry_version_and_segment_boundaries_are_enforced() {
        let a = sample(1, 0x0800);
        assert_eq!(irq11_plan(&a[..63], ROUTER, AUDIO, 1), Err(RouteRefusal::BadTable));
        assert_eq!(irq11_plan(&[0; 64], ROUTER, AUDIO, 1), Err(RouteRefusal::NoTable));
        let mut bad = a;
        bad[5] = 2;
        seal(&mut bad);
        assert_eq!(irq11_plan(&bad, ROUTER, AUDIO, 1), Err(RouteRefusal::BadTable));
        bad = a;
        bad[33] ^= 1;
        assert_eq!(irq11_plan(&bad, ROUTER, AUDIO, 1), Err(RouteRefusal::BadTable));
        let mut extended = [0; 65568];
        extended[65504..].copy_from_slice(&a);
        assert_eq!(irq11_plan(&extended, ROUTER, AUDIO, 1), Err(RouteRefusal::BadTable));
    }
}
