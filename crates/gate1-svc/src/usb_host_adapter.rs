//! Integrated FERRIC.JLM implementation of ferric-usb-host's link seam.
//! The existing Jemm primitives and INT 33h state remain authoritative.
use crate::{inb, jemm_platform, mouse_feed_usb, mouse_set_present, outb, pci_read32, pci_write32};

#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_port_read8(port: u16) -> u8 {
    unsafe { inb(port) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_port_write8(port: u16, value: u8) {
    unsafe { outb(port, value) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_pci_read32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    unsafe { pci_read32(bus, dev, func, off) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_pci_write32(bus: u8, dev: u8, func: u8, off: u8, value: u32) {
    unsafe { pci_write32(bus, dev, func, off, value) }
}
#[unsafe(no_mangle)]
extern "C" fn usb_host_mouse_present() {
    mouse_set_present()
}
#[unsafe(no_mangle)]
extern "C" fn usb_host_mouse_feed(dx: i32, dy: i32, buttons: u8) {
    mouse_feed_usb(dx, dy, buttons)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_map_mmio(phys: u32, npages: u32) -> u32 {
    unsafe { jemm_platform::map_mmio(phys, npages) }
}
#[unsafe(no_mangle)]
extern "C" fn usb_host_delay_ms(ms: u32) {
    jemm_platform::delay_ms(ms)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_lock_dma(lin: u32, len: u32, phys: *mut u32) -> u32 {
    let Some(addr) = (unsafe { jemm_platform::vdmad_lock_dma_region_pci(lin, len) }) else {
        return 0;
    };
    // The only caller supplies a live, aligned local output pointer.
    unsafe { phys.write(addr) };
    1
}
#[unsafe(no_mangle)]
unsafe extern "C" fn usb_host_unlock_dma(lin: u32, len: u32) {
    unsafe { jemm_platform::vdmad_unlock_dma_region(lin, len) }
}
