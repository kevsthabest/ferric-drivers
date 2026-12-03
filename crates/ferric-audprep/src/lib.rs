//! Standalone ALi M5451 preparation for VSBHDA. Does not own playback or DMA.
#![cfg_attr(not(test), no_std)]
#![deny(warnings)]

use core::cell::UnsafeCell;
#[path = "../../gate1-svc/src/ali5451_hw.rs"]
mod hw;
use hw::HardwareState;

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }

struct State {
    hardware: HardwareState,
    attempted: bool,
    ready: bool,
}
struct Resident(UnsafeCell<State>);
// Jemm runs these private entry points with interrupts masked on one CPU.
unsafe impl Sync for Resident {}
static STATE: Resident = Resident(UnsafeCell::new(State {
    hardware: HardwareState::new(), attempted: false, ready: false,
}));

fn matches_dynabook(audio: u32, subsystem: u32, bridge: u32) -> bool {
    audio == 0x5451_10b9 && subsystem == 0x0004_1179 && bridge == 0x1533_10b9
}

#[unsafe(no_mangle)]
extern "C" fn audprep_start() -> u32 {
    let s = unsafe { &mut *STATE.0.get() };
    if s.attempted { return 6; }
    // This IRQ-routing sequence is qualified only as a candidate for the
    // DynaBook topology, not arbitrary boards carrying an M5451 chip.
    let audio = unsafe { pci_read32(0, 6, 0, 0) };
    let subsystem = unsafe { pci_read32(0, 6, 0, 0x2c) };
    let bridge = unsafe { pci_read32(0, 7, 0, 0) };
    if !matches_dynabook(audio, subsystem, bridge) { return 1; }
    // Even failure after this point may leave registers changed. Refuse
    // detach/retry and require a reboot rather than claiming restoration.
    s.attempted = true;
    let rc = hw::open(&mut s.hardware, false, Some((0, 6, 0)));
    if rc != 0 { return rc; }
    let rc = hw::setup_codec(&mut s.hardware);
    if rc != 0 { return rc; }
    hw::route_audio_irq(&mut s.hardware);
    if s.hardware.irq_line != 11 || unsafe { pci_read32(0, 6, 0, 0x3c) } & 0xff != 11 { return 7; }
    s.ready = true;
    0
}

// A validated caller always receives a fully initialized diagnostic
// snapshot. Return 1 means setup is not ready: the snapshot may reflect
// a partial setup and must not be used to start DMA or enable audio.
#[unsafe(no_mangle)]
unsafe extern "C" fn audprep_status(out: *mut hw::AudioInfo) -> u32 {
    let s = unsafe { &*STATE.0.get() };
    unsafe { out.write_unaligned(s.hardware.info()); }
    if s.ready { 0 } else { 1 }
}

#[unsafe(no_mangle)]
extern "C" fn audprep_can_unload() -> u32 {
    u32::from(!unsafe { &*STATE.0.get() }.attempted)
}

#[cfg(target_arch = "x86")]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe { core::arch::asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack)); }
    value
}
#[cfg(not(target_arch = "x86"))]
unsafe fn inb(_: u16) -> u8 { 0xff }

#[cfg(target_arch = "x86")]
unsafe fn pci_read32(bus: u8, dev: u8, func: u8, reg: u8) -> u32 {
    let address = pci_address(bus, dev, func, reg);
    let value: u32;
    unsafe { core::arch::asm!(
        "out dx, eax", "add dx, 4", "in eax, dx",
        inout("dx") 0xcf8u16 => _, inout("eax") address => value, options(nostack)
    ); }
    value
}
#[cfg(not(target_arch = "x86"))]
unsafe fn pci_read32(_: u8, _: u8, _: u8, _: u8) -> u32 { u32::MAX }

#[cfg(target_arch = "x86")]
unsafe fn pci_write32(bus: u8, dev: u8, func: u8, reg: u8, value: u32) {
    let address = pci_address(bus, dev, func, reg);
    unsafe { core::arch::asm!(
        "out dx, eax", "add dx, 4", "mov eax, {value:e}", "out dx, eax",
        inout("dx") 0xcf8u16 => _, inout("eax") address => _, value = in(reg) value,
        options(nostack)
    ); }
}
#[cfg(not(target_arch = "x86"))]
unsafe fn pci_write32(_: u8, _: u8, _: u8, _: u8, _: u32) {}

#[cfg(target_arch = "x86")]
fn pci_address(bus: u8, dev: u8, func: u8, reg: u8) -> u32 {
    0x8000_0000 | ((bus as u32) << 16) | (((dev & 31) as u32) << 11)
        | (((func & 7) as u32) << 8) | u32::from(reg & 0xfc)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unknown_board_and_missing_device_without_retaining() {
        assert!(matches_dynabook(0x5451_10b9, 0x0004_1179, 0x1533_10b9));
        for input in [(u32::MAX, 0x0004_1179, 0x1533_10b9),
                      (0x5451_10b9, 0, 0x1533_10b9),
                      (0x5451_10b9, 0x0004_1179, u32::MAX)] {
            assert!(!matches_dynabook(input.0, input.1, input.2));
        }
        assert_eq!(audprep_start(), 1);
        assert_eq!(audprep_can_unload(), 1);
        let mut info = hw::AudioInfo::default();
        assert_eq!(unsafe { audprep_status(&mut info) }, 1);
        assert_eq!(info.present, 0);
    }
}
