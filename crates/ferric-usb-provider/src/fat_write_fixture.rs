// SPDX-License-Identifier: GPL-2.0-only
use super::{EmuBlock, FAT_UNITS, fat_buffer, fat_live_generation};

// QEMU-only test mode. The native NEC configuration does not compile this
// code, even if someone enables the feature in that configuration.
pub(super) fn dispatch(state: EmuBlock, verb: u32, arg: u32, src: u32) -> u32 {
    use ferric_usb_host::ohci;
    if verb == 0x6b { return 0x4657; }
    let binding = unsafe { &mut *FAT_UNITS.0.get() };
    let Some(units) = binding.map.as_mut() else { return 0; };
    if verb == 0x70 {
        // Finish a DOS request with a SCSI cache synchronization.
        if arg >= 4 || binding.assigned & (1 << arg) == 0
            || units.unit(arg as u8, fat_live_generation()).is_none() { return 0; }
        let good = unsafe { ohci::gate1_usb_msc_flush() } == 1;
        if !good { let _ = units.unit(0, None); }
        return u32::from(good);
    }
    if !(0x6c..=0x6f).contains(&verb) || !fat_buffer(state, src, 512) { return 0; }
    let index = (verb - 0x6c) as u8;
    if binding.assigned & (1 << index) == 0 { return 0; }
    let Some(unit) = units.unit(index, fat_live_generation()) else { return 0; };
    let Some(lba) = unit.translate(arg, 1) else { return 0; };
    let ok = unsafe { ohci::gate1_usb_msc_write_sec(lba, src) } == 1;
    if !ok { let _ = units.unit(0, None); }
    u32::from(ok)
}
