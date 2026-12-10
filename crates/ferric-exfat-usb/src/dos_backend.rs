// SPDX-License-Identifier: GPL-2.0-only
use super::{exfat_ro, read_sector};
pub use exfat_ro::{ExfatEntry as Entry, ExfatVolume as Volume};

pub fn mount(sectors: u32, slot: u8) -> Option<Volume> {
    exfat_ro::mount_slot_ro(sectors, slot, read_sector)
}
pub fn find(v: &Volume, path: &[u16]) -> Option<Entry> {
    exfat_ro::find_path(v, path, read_sector)
}
pub fn read(v: &Volume, e: &Entry, pos: u64, out: &mut [u8]) -> usize {
    let len = e.data_len.saturating_sub(pos).min(out.len() as u64) as usize;
    let initialized = e.valid_len.saturating_sub(pos).min(len as u64) as usize;
    // exFAT valid data length can be shorter than the logical file. DOS
    // must see zeros there, not bytes left on disk before allocation.
    if initialized != 0
        && exfat_ro::read_entry_data(v, e, pos, &mut out[..initialized], read_sector) != initialized
    { return 0; }
    out[initialized..len].fill(0);
    len
}
pub const fn root(v: &Volume) -> u32 { v.root_cluster }
pub fn dir(e: &Entry) -> Option<u32> { (e.first_cluster >= 2).then_some(e.first_cluster) }
pub fn each(v: &Volume, dir: u32, visit: impl FnMut(&Entry) -> bool) {
    exfat_ro::for_each_dir_entry(v, dir, read_sector, visit);
}
