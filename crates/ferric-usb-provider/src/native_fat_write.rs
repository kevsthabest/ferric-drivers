// SPDX-License-Identifier: GPL-2.0-only
use super::{EmuBlock, FAT_UNITS, fat_buffer, fat_info, fat_live_generation, scoped_writes_stopped, stop_scoped_writes};
use core::cell::UnsafeCell;
use ferric_usb_host::{
    fat_write_scope::{PIN_BYTES, Pin, Scope}, ohci,
};

static PIN: &[u8; PIN_BYTES] = include_bytes!(env!("FERRIC_NATIVE_FAT_PIN_PATH"));
enum Lane { Unchecked, Armed(Scope), Retired }
struct State(UnsafeCell<Lane>);
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Lane::Unchecked));

pub(super) fn dispatch(state: EmuBlock, verb: u32, arg: u32, src: u32) -> u32 {
    if scoped_writes_stopped() { return 0; }
    // Same serialized V86 dispatcher as the read-only DOS map.
    let lane = unsafe { &mut *STATE.0.get() };
    if verb == 0x6b && matches!(lane, Lane::Unchecked) {
        *lane = Lane::Retired; // one admission attempt, even on refusal
        let Some(pin) = Pin::parse(PIN) else { return 0; };
        let Some(info) = fat_info() else { return 0; };
        if fat_live_generation() != Some(info.media_gen) { return 0; }
        let bind = pin.bind(info.total_sectors, info.media_gen, |lba, b| unsafe {
            ohci::gate1_usb_msc_read_sec(lba, b.as_mut_ptr() as u32) == 1
        });
        let Some(scope) = bind else { return 0; };
        if fat_live_generation() != Some(info.media_gen) { return 0; }
        *lane = Lane::Armed(scope);
    }
    let Lane::Armed(scope) = *lane else { return 0; };
    let generation = fat_live_generation();
    if !fat_info().is_some_and(|i| scope.same_media(i.total_sectors, generation)) {
        *lane = Lane::Retired;
        stop_scoped_writes();
        return 0;
    }
    if verb == 0x6b { return 0x4657; }
    let binding = unsafe { &mut *FAT_UNITS.0.get() };
    let Some(units) = binding.map.as_mut() else { return 0; };
    let index = if verb == 0x70 { arg } else if (0x6c..=0x6f).contains(&verb) {
        verb - 0x6c
    } else { return 0; };
    if index >= 4 || binding.assigned & (1 << index) == 0 { return 0; }
    let Some(unit) = units.unit(index as u8, generation) else { return 0; };
    if !scope.permits(unit) { return 0; }
    let ok = if verb == 0x70 {
        unsafe { ohci::gate1_usb_msc_flush() == 1 }
    } else {
        if !fat_buffer(state, src, 512) { return 0; }
        let Some(lba) = scope.lba(unit, arg, 1) else { return 0; };
        unsafe { ohci::gate1_usb_msc_write_sec(lba, src) == 1 }
    };
    if !ok || !scope.same_media(fat_info().map_or(0, |i| i.total_sectors), fat_live_generation()) {
        *lane = Lane::Retired;
        stop_scoped_writes();
        let _ = units.unit(0, None);
        return 0;
    }
    1
}
