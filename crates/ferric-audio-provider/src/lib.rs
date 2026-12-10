// SPDX-License-Identifier: GPL-2.0-only
//! Inventory-only ALi audio JLM. No codec, PCI data, PIC, or DMA writes.
#![no_std]

use ferric_audio_core::{PirLocation, irq11_plan};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

const AUDIO: u32 = 0x5451_10b9;
const ROUTER: u32 = 0x1533_10b9;

unsafe extern "C" {
    fn aud_preview_cfg_read(selector: u32) -> u32;
}

fn pci(device: u8, function: u8, off: u8) -> u32 {
    unsafe { aud_preview_cfg_read(0x8000_0000 | (u32::from(device) << 11)
        | (u32::from(function) << 8) | u32::from(off)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_preview_probe() -> u32 {
    let mut audio = None;
    let mut router = None;
    let mut duplicate = false;
    for device in 0..32 {
        let id = pci(device, 0, 0);
        if matches!(id as u16, 0 | u16::MAX) { continue; }
        let limit = if pci(device, 0, 0x0c) & (1 << 23) != 0 { 8 } else { 1 };
        for function in 0..limit {
            let found = PirLocation { bus: 0, device, function };
            match pci(device, function, 0) {
                AUDIO => duplicate |= audio.replace(found).is_some(),
                ROUTER => duplicate |= router.replace(found).is_some(),
                _ => {}
            }
        }
    }
    if duplicate { return 2; }
    let Some(audio) = audio else { return 1; };
    let Some(router) = router else { return 2; };
    let class = pci(audio.device, audio.function, 0x08) >> 16;
    let pin = (pci(audio.device, audio.function, 0x3c) >> 8) as u8;
    if class != 0x0401 || !(1..=4).contains(&pin) { return 2; }
    // BIOS shadow F-segment is read-only throughout the preview call. This
    // region is only referenced after detecting both exact ALi devices.
    let rom = unsafe { core::slice::from_raw_parts(0xf0000 as *const u8, 65536) };
    if irq11_plan(rom, router, audio, pin).is_ok() { 0 } else { 2 }
}

#[cfg(feature = "reviewed-setup")]
mod reviewed_setup;

#[cfg(feature = "cold-rehearsal")]
mod cold_rehearsal;
