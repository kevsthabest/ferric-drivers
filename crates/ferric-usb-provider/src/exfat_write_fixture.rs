// SPDX-License-Identifier: GPL-2.0-only
//! Fixed-operation QEMU test. Not a DOS filesystem write API.
#[allow(dead_code)]
#[path = "../../ferric-exfat/src/exfat_ro.rs"]
pub(crate) mod exfat_ro;
#[allow(dead_code)]
#[path = "../../ferric-exfat/src/exfat_rw.rs"]
mod exfat_rw;

use super::{fat_info, fat_live_generation, Flag};
use core::cell::{Cell, UnsafeCell};
use ferric_usb_host::ohci;

static USED: Flag = Flag(UnsafeCell::new(false));
const NAME: &[u16] = &[78, 69, 87, 46, 66, 73, 78];
const SEED: &[u16] = &[80, 82, 79, 66, 69, 46, 84, 88, 84];
const LEN: usize = 1301;
const FIRST: u32 = 139264;
const SECTORS: u32 = 96;

pub(super) fn create(slot: u32, ptr: u32) -> u32 {
    // Slot is the only input. No DOS buffer, LBA, filename or payload.
    if slot != 2 || ptr != 0 || unsafe { *USED.0.get() } { return 0; }
    let payload: [u8; LEN] = core::array::from_fn(|i| ((i * 29) ^ (i >> 2)) as u8);
    create_with_payload(NAME, &payload, true)
}

pub(super) fn create_with_payload(name: &[u16], payload: &[u8], one_shot: bool) -> u32 {
    if payload.is_empty() || payload.len() > abi::dos_create_name::MAX_CREATE_BYTES || unsafe { *USED.0.get() } { return 0; }
    let len = payload.len() as u64;
    let Some(info) = fat_info() else { return 0; };
    let generation = info.media_gen;
    let alive = || fat_live_generation() == Some(generation);
    if !alive() { return 0; }
    let raw_read = |lba, b: &mut [u8; 512]| unsafe {
        ohci::gate1_usb_msc_read_sec(lba, b.as_mut_ptr() as u32) == 1
    };
    use abi::partition::{self, Kind};
    let mut selected = None;
    if partition::visit(info.total_sectors, raw_read, |p, _| {
        if p.slot != 2 { return false; }
        if p.first == FIRST && p.sectors == SECTORS && matches!(p.kind, Kind::Mbr(7) | Kind::GptBasic) {
            selected = Some(p);
        }
        true
    }).is_err() { return 0; }
    let Some(selected) = selected else { return 0; };
    let Some(vol) = exfat_ro::mount_slot_ro(info.total_sectors, selected.slot, raw_read) else { return 0; };
    // Only the generated mixed FAT16 / exFAT / NTFS fixture is allowed.
    let last = FIRST + SECTORS;
    let read = |lba, b: &mut [u8; 512]| (FIRST..last).contains(&lba) && raw_read(lba, b);
    let mut boot = [0; 512];
    let mut backup = [0; 512];
    if vol.part_lba != FIRST || info.total_sectors != last + 33
        || vol.serial != 0x66726578 || vol.sec_per_clus != 1
        || vol.cluster_count != 70 || vol.root_cluster != 4
        || vol.bitmap_cluster != 2 || vol.upcase_cluster != 3
        || !read(FIRST, &mut boot) || !read(FIRST + 12, &mut backup)
        || boot != backup || boot[106] != 0 || boot[107] != 0 || boot[110] != 1
        || u64::from_le_bytes(boot[72..80].try_into().unwrap()) != 96
        || exfat_ro::find_path(&vol, name, read).is_some()
    { return 0; }
    let Some(seed) = exfat_ro::find_path(&vol, SEED, read) else { return 0; };
    let mut contents = [0; 35];
    if exfat_ro::read_entry_data(&vol, &seed, 0, &mut contents, read) != contents.len()
        || &contents != b"Ferric standalone read-only exFAT\r\n" || !alive()
    { return 0; }

    // Latch before the first mutation. An uncertain write or barrier
    // permanently retires this boot's writer. A clean mode-15 commit may
    // admit a new name; the mode-14 fixed fixture is strictly one-shot.
    unsafe { *USED.0.get() = true; }
    let failed = Cell::new(false);
    let write = |lba: u32, b: &[u8; 512]| {
        let ok = !failed.get() && (FIRST..last).contains(&lba) && alive()
            && unsafe { ohci::gate1_usb_msc_write_sec(lba, b.as_ptr() as u32) == 1 };
        if !ok { failed.set(true); }
        ok
    };
    let flush = || !failed.get() && alive() && unsafe { ohci::gate1_usb_msc_flush() == 1 };
    if !exfat_rw::set_volume_dirty(&vol, true, read, write) || !flush() { return 0; }
    let Some(loc) = exfat_rw::create_entry(&vol, vol.root_cluster, None, name, 0x20,
        (1 << 21) | (1 << 16), read, write) else { return 0; };
    let mut alloc = exfat_rw::Alloc::EMPTY;
    if !exfat_rw::ensure_capacity(&vol, &mut alloc, len, read, write)
        || exfat_rw::write_with_cursor(&vol, &alloc, &mut (0, 0, 0), 0, payload, read, write) != payload.len()
        || !flush()
    { return 0; }
    if !exfat_rw::patch_stream(&vol, &loc, Some((alloc.first_cluster, len, len, alloc.no_fat_chain)), None, read, write) || !flush() { return 0; }
    if !exfat_rw::set_volume_dirty(&vol, false, read, write) || !flush() { return 0; }
    if !alive() { return 0; }
    if !one_shot { unsafe { *USED.0.get() = false; } }
    1
}
