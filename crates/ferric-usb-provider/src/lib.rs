// SPDX-License-Identifier: GPL-2.0-only
//! Inventory and unstarted ownership preparation. No activation is linked.
#![no_std]
#![deny(warnings)]

#[cfg(all(target_arch = "x86", feature="prepare-only"))]
mod prepare;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[cfg(target_arch = "x86")]
unsafe extern "C" {
    fn usbstand_pci_read(address: u32) -> u32;
}

#[cfg(target_arch = "x86")]
fn pci_bus0(dev: u8, func: u8, offset: u8) -> u32 {
    let address = 0x8000_0000 | (u32::from(dev) << 11)
        | (u32::from(func) << 8) | u32::from(offset);
    unsafe { usbstand_pci_read(address) }
}

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_inventory() -> u32 {
    #[cfg(target_arch = "x86")]
    {
        let counts = ferric_usb_host::inventory::count_bus0(pci_bus0);
        u32::from(counts.ohci) | (u32::from(counts.ehci) << 16)
    }
    #[cfg(not(target_arch = "x86"))]
    0
}

#[cfg(all(target_arch = "x86", any(feature = "scoped-exfat-write", all(feature = "fat-write-fixture", not(feature = "ss2000m-start")))))]
pub(crate) use prepare::exfat_ro;
