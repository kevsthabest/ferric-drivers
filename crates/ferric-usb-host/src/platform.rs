// SPDX-License-Identifier: GPL-2.0-only
//! Link-time bridge. Every runtime adapter must supply these operations.
//! No dynamic registration, new DOS ABI, or fallback hardware owner.
unsafe extern "C" {
    fn usb_host_port_read8(port: u16) -> u8;
    fn usb_host_port_write8(port: u16, value: u8);
    fn usb_host_pci_read32(bus: u8, dev: u8, func: u8, off: u8) -> u32;
    fn usb_host_pci_write32(bus: u8, dev: u8, func: u8, off: u8, value: u32);
    fn usb_host_mouse_present();
    fn usb_host_mouse_feed(dx: i32, dy: i32, buttons: u8);
}

pub(crate) unsafe fn inb(port: u16) -> u8 {
    unsafe { usb_host_port_read8(port) }
}
pub(crate) unsafe fn outb(port: u16, value: u8) {
    unsafe { usb_host_port_write8(port, value) }
}
pub(crate) unsafe fn pci_read32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    unsafe { usb_host_pci_read32(bus, dev, func, off) }
}
pub(crate) unsafe fn pci_write32(bus: u8, dev: u8, func: u8, off: u8, value: u32) {
    unsafe { usb_host_pci_write32(bus, dev, func, off, value) }
}
pub(crate) fn mouse_set_present() {
    unsafe { usb_host_mouse_present() }
}
pub(crate) fn mouse_feed_usb(dx: i32, dy: i32, buttons: u8) {
    unsafe { usb_host_mouse_feed(dx, dy, buttons) }
}

pub(crate) mod jemm_platform {
    unsafe extern "C" {
        fn usb_host_map_mmio(phys: u32, npages: u32) -> u32;
        fn usb_host_delay_ms(ms: u32);
        fn usb_host_lock_dma(lin: u32, len: u32, phys: *mut u32) -> u32;
        fn usb_host_unlock_dma(lin: u32, len: u32);
    }

    pub(crate) unsafe fn map_mmio(phys: u32, npages: u32) -> u32 {
        unsafe { usb_host_map_mmio(phys, npages) }
    }
    pub(crate) fn delay_ms(ms: u32) {
        unsafe { usb_host_delay_ms(ms) }
    }
    pub(crate) unsafe fn vdmad_lock_dma_region_pci(lin: u32, len: u32) -> Option<u32> {
        let mut phys = 0;
        if unsafe { usb_host_lock_dma(lin, len, &mut phys) } == 1 {
            Some(phys)
        } else {
            None
        }
    }
    pub(crate) unsafe fn vdmad_unlock_dma_region(lin: u32, len: u32) {
        unsafe { usb_host_unlock_dma(lin, len) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};

    static LAST_PORT_WRITE: AtomicU32 = AtomicU32::new(0);
    static MOUSE_X: AtomicI32 = AtomicI32::new(0);
    static MOUSE_Y: AtomicI32 = AtomicI32::new(0);
    static MOUSE_BUTTONS: AtomicU32 = AtomicU32::new(0);

    // These are link-time fixtures for the controller library's native tests,
    // not fallback implementations in either JLM.
    #[unsafe(no_mangle)]
    extern "C" fn usb_host_port_read8(port: u16) -> u8 {
        port as u8
    }
    #[unsafe(no_mangle)]
    extern "C" fn usb_host_port_write8(port: u16, value: u8) {
        LAST_PORT_WRITE.store(((port as u32) << 8) | value as u32, Ordering::Relaxed);
    }
    #[unsafe(no_mangle)]
    extern "C" fn usb_host_mouse_feed(dx: i32, dy: i32, buttons: u8) {
        MOUSE_X.store(dx, Ordering::Relaxed);
        MOUSE_Y.store(dy, Ordering::Relaxed);
        MOUSE_BUTTONS.store(buttons as u32, Ordering::Relaxed);
    }

    #[test]
    fn forwards_full_port_number_and_signed_mouse_motion() {
        unsafe { outb(0x1234, 0xcd) };
        assert_eq!(LAST_PORT_WRITE.load(Ordering::Relaxed), 0x1234cd);
        assert_eq!(unsafe { inb(0x6789) }, 0x89);
        mouse_feed_usb(-701, 920, 5);
        assert_eq!(MOUSE_X.load(Ordering::Relaxed), -701);
        assert_eq!(MOUSE_Y.load(Ordering::Relaxed), 920);
        assert_eq!(MOUSE_BUTTONS.load(Ordering::Relaxed), 5);
    }
}
