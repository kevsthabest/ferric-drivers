// SPDX-License-Identifier: GPL-2.0-only
//! Checked filesystem commit shared by isolated emulator and native writers.
#[allow(dead_code)]
#[path = "../../ferric-exfat/src/exfat_ro.rs"]
pub(crate) mod exfat_ro;
#[allow(dead_code)]
#[path = "../../ferric-exfat/src/exfat_rw.rs"]
mod exfat_rw;

pub(super) fn commit(
    vol: &exfat_ro::ExfatVolume, name: &[u16], payload: &[u8],
    read: impl Fn(u32, &mut [u8; 512]) -> bool + Copy,
    write: impl Fn(u32, &[u8; 512]) -> bool + Copy,
    flush: impl Fn() -> bool,
) -> bool {
    let len = payload.len() as u64;
    if !exfat_rw::set_volume_dirty(vol, true, read, write) || !flush() { return false; }
    let Some(loc) = exfat_rw::create_entry(vol, vol.root_cluster, None, name, 0x20,
        (1 << 21) | (1 << 16), read, write) else { return false; };
    let mut alloc = exfat_rw::Alloc::EMPTY;
    if !exfat_rw::ensure_capacity(vol, &mut alloc, len, read, write)
        || exfat_rw::write_with_cursor(vol, &alloc, &mut (0, 0, 0), 0, payload, read, write) != payload.len()
        || !flush()
    { return false; }
    if !exfat_rw::patch_stream(vol, &loc, Some((alloc.first_cluster, len, len, alloc.no_fat_chain)), None, read, write) || !flush() { return false; }
    if !exfat_rw::set_volume_dirty(vol, false, read, write) || !flush() { return false; }
    true
}
