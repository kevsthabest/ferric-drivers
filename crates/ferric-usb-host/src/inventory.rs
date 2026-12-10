// SPDX-License-Identifier: GPL-2.0-only
//! Read-only USB host inventory on the primary PCI bus. No BAR or MMIO
//! access, configuration-data writes, requests, DMA or controller enable.

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Counts {
    pub ohci: u16,
    pub ehci: u16,
}

/// The reader sees device, function and an aligned configuration offset.
/// Scan only bus 0; controllers behind PCI bridges are not reported.
pub fn count_bus0(mut read: impl FnMut(u8, u8, u8) -> u32) -> Counts {
    let mut counts = Counts::default();
    for dev in 0..32 {
        let id0 = read(dev, 0, 0);
        if id0 == u32::MAX || id0 as u16 == u16::MAX || id0 as u16 == 0 {
            continue;
        }
        let header = read(dev, 0, 0x0c);
        let functions = if header != u32::MAX && header & (1 << 23) != 0 { 8 } else { 1 };
        for func in 0..functions {
            if func != 0 {
                let id = read(dev, func, 0);
                if id == u32::MAX || id as u16 == u16::MAX || id as u16 == 0 {
                    continue;
                }
            }
            match read(dev, func, 8) >> 8 {
                0x0c_03_10 => counts.ohci += 1,
                0x0c_03_20 => counts.ehci += 1,
                _ => {}
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_companions_and_ehci_but_not_xhci() {
        let result = count_bus0(|d, f, o| match (d, f, o) {
            (12, 0..=3, 0) => 0x0035_1033,
            (12, 0, 0x0c) => 1 << 23,
            (12, 0..=1, 8) => 0x0c03_1000,
            (12, 2, 8) => 0x0c03_2001,
            (12, 3, 8) => 0x0c03_3001,
            _ => u32::MAX,
        });
        assert_eq!(result, Counts { ohci: 2, ehci: 1 });
    }

    #[test]
    fn skips_invalid_slots_and_never_reads_configuration_outside_header() {
        let result = count_bus0(|d, f, o| {
            assert!(matches!(o, 0 | 8 | 0x0c));
            assert_eq!(f, 0);
            if d == 0 { 0 } else { u32::MAX }
        });
        assert_eq!(result, Counts::default());
    }
}

/// Select only the documented primary USB function of the DynaBook SS 2000M
/// topology. This is PCI identity corroboration, not a platform fingerprint
/// or an admission decision: it does not bind any historic BAR or COMMAND
/// value, nor authorize access to the other two NEC functions.
pub fn ss2000m_primary_ohci(mut read: impl FnMut(u8, u8, u8) -> u32)
    -> Option<crate::ohci_admission::Slot>
{
    const CHIPSET: [(u8, u8, u32); 5] = [
        (0, 0, 0x1644_10b9), (0x11, 0, 0x0617_1179),
        (0x0c, 0, 0x0035_1033), (0x0c, 1, 0x0035_1033),
        (0x0c, 2, 0x00e0_1033),
    ];
    for (dev, func, id) in CHIPSET {
        if read(dev, func, 0) != id { return None; }
    }
    let header = read(0x0c, 0, 0x0c);
    if header == u32::MAX || (header >> 16) as u8 != 0x80 { return None; }
    for (func, class_rev) in [(0, 0x0c03_1041), (1, 0x0c03_1041), (2, 0x0c03_2002)] {
        if read(0x0c, func, 8) != class_rev { return None; }
    }
    crate::ohci_admission::Slot::bus0(0x0c, 0)
}

/// Restrict the active candidate to the primary aperture seen in both
/// archived captures, verified anew as the exact BAR. Siblings need not be
/// assigned, but cannot use that page or advertise an unknown decode.
pub fn ss2000m_start_aperture(primary: u32, companion: u32, ehci: u32) -> bool {
    primary == 0xf7eb_f000 && [companion, ehci].into_iter().all(|bar| {
        bar != u32::MAX && (bar == 0 || (bar & 1 == 0 && bar & !0xfff != primary))
    })
}

#[cfg(test)]
mod ss2000m_test {
    use super::*;

    fn captured_identity(d: u8, f: u8, off: u8) -> u32 {
        match (d, f, off) {
            (0, 0, 0) => 0x1644_10b9,
            (0x11, 0, 0) => 0x0617_1179,
            (0x0c, 0 | 1, 0) => 0x0035_1033,
            (0x0c, 2, 0) => 0x00e0_1033,
            (0x0c, 0, 0x0c) => 0x0080_0000,
            (0x0c, 0 | 1, 8) => 0x0c03_1041,
            (0x0c, 2, 8) => 0x0c03_2002,
            _ => panic!("selector read an address outside the identity witness"),
        }
    }

    #[test]
    fn start_aperture_refuses_changed_primary_and_peer_aliases() {
        assert!(ss2000m_start_aperture(0xf7eb_f000, 0, 0));
        assert!(ss2000m_start_aperture(0xf7eb_f000, 0xf7eb_e000, 0xf7eb_df00));
        assert!(!ss2000m_start_aperture(0xf7eb_e000, 0, 0));
        assert!(!ss2000m_start_aperture(0xf7eb_f000, 0xf7eb_f000, 0));
        assert!(!ss2000m_start_aperture(0xf7eb_f000, 0, 0xf7eb_ff00));
        assert!(!ss2000m_start_aperture(0xf7eb_f000, 0, u32::MAX));
        assert!(!ss2000m_start_aperture(0xf7eb_f000, 1, 0));
    }

    #[test]
    fn selects_primary_even_with_identical_ohci_companion() {
        let slot = ss2000m_primary_ohci(captured_identity).unwrap();
        assert_eq!((slot.device(), slot.function()), (0x0c, 0));
    }

    #[test]
    fn refuses_missing_and_unexpected_identity_parts() {
        for changed in [(0, 0, 0), (0x11, 0, 0), (0xc, 0, 0), (0xc, 1, 0),
                        (0xc, 2, 0), (0xc, 0, 0x0c), (0xc, 0, 8), (0xc, 1, 8), (0xc, 2, 8)] {
            assert_eq!(ss2000m_primary_ohci(|d, f, o| {
                if (d, f, o) == changed { u32::MAX } else { captured_identity(d, f, o) }
            }), None);
        }
    }
}
