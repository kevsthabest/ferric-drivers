// SPDX-License-Identifier: GPL-2.0-only
//! Inventory-only JLM: no controller activation is linked into the image.
#![no_std]
#![deny(warnings)]

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[cfg(target_arch = "x86")]
unsafe extern "C" {
    fn usbstand_pci_read(address: u32) -> u32;
}

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_inventory() -> u32 {
    #[cfg(target_arch = "x86")]
    {
        let counts = ferric_usb_host::inventory::count_bus0(|dev, func, offset| {
            let address = 0x8000_0000 | (u32::from(dev) << 11)
                | (u32::from(func) << 8) | u32::from(offset);
            unsafe { usbstand_pci_read(address) }
        });
        u32::from(counts.ohci) | (u32::from(counts.ehci) << 16)
    }
    #[cfg(not(target_arch = "x86"))]
    0
}
