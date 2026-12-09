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
