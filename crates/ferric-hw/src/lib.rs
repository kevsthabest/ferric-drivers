//! Pure, host-testable hardware resource arithmetic shared by Ferric drivers.
//! Global device ownership is not implemented here; privileged PCI access is isolated in pci.
#![no_std]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(warnings)]

pub mod pci;
pub mod ownership;

/// PCI configuration mechanism #1 address. Reject invalid BDF and unaligned offsets.
pub const fn pci_config_address(bus: u8, device: u8, function: u8, offset: u8) -> Option<u32> {
    if device >= 32 || function >= 8 || offset & 3 != 0 {
        return None;
    }
    Some(0x8000_0000 | ((bus as u32) << 16) | ((device as u32) << 11)
        | ((function as u32) << 8) | offset as u32)
}

/// Decode an assigned 32-bit memory BAR without discarding its subpage offset.
/// I/O BARs, non-32-bit memory BARs, zero addresses and absent functions are rejected.
pub const fn memory_bar32(raw: u32) -> Option<u32> {
    let base = raw & 0xFFFF_FFF0;
    if raw & 7 != 0 || raw == u32::MAX || base == 0 {
        None
    } else {
        Some(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_bar_types() {
        for raw in [0, 1, 4, 0xFFFF_FFFF, 0x1234_0001, 0x1234_0004] {
            assert_eq!(memory_bar32(raw), None);
        }
        assert_eq!(memory_bar32(0x1234_0008), Some(0x1234_0000));
    }

    #[test]
    fn pci_address_bounds() {
        assert_eq!(pci_config_address(0, 0x12, 0, 0x10), Some(0x8000_9010));
        assert_eq!(pci_config_address(2, 0, 1, 0xFC), Some(0x8002_01FC));
        assert!(pci_config_address(0, 32, 0, 0).is_none());
        assert!(pci_config_address(0, 0, 8, 0).is_none());
        assert!(pci_config_address(0, 0, 0, 3).is_none());
    }
}
