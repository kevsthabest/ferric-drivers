// SPDX-License-Identifier: GPL-2.0-only
use super::{core_read_sector, ntfs_ro, scratch};
pub use ntfs_ro::{NtfsEntry as Entry, NtfsVolume as Volume};

pub fn mount(sectors: u32, slot: u8) -> Option<Volume> {
    ntfs_ro::mount_slot(&mut scratch().rec, sectors, slot, core_read_sector)
}
pub fn find(v: &Volume, path: &[u16]) -> Option<Entry> {
    let sc = scratch();
    ntfs_ro::find_path(v, path, &mut sc.rec, &mut sc.indx, core_read_sector)
        .filter(|e| e.record >= 16)
}
pub fn read(v: &Volume, e: &Entry, pos: u64, out: &mut [u8]) -> usize {
    ntfs_ro::read_entry_data(v, e, pos, out, &mut scratch().rec, core_read_sector)
}
pub const fn root(_: &Volume) -> u32 { ntfs_ro::ROOT_RECORD as u32 }
pub fn dir(e: &Entry) -> Option<u32> { u32::try_from(e.record).ok() }
pub fn each(v: &Volume, dir: u32, mut visit: impl FnMut(&Entry) -> bool) {
    let sc = scratch();
    ntfs_ro::for_each_dir_entry(v, u64::from(dir), &mut sc.rec, &mut sc.indx, core_read_sector,
        |e| e.record < 16 || visit(e));
}
