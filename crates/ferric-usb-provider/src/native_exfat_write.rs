// SPDX-License-Identifier: GPL-2.0-only
use super::{exfat_transaction, exfat_ro, fat_info, fat_live_generation, scoped_writes_stopped, stop_scoped_writes};
use abi::partition::{Kind, Partition};
use core::cell::{Cell, UnsafeCell};
use ferric_usb_host::{fat_write_scope::{PIN_BYTES, Pin, Scope}, ohci};

static PIN: &[u8; PIN_BYTES] = include_bytes!(env!("FERRIC_NATIVE_EXFAT_PIN_PATH"));
enum Lane { Unchecked, Armed(Scope), Retired }
struct State(UnsafeCell<Lane>);
unsafe impl Sync for State {}
static STATE: State = State(UnsafeCell::new(Lane::Unchecked));

fn clean_geometry(p: Partition, boot: &[u8; 512]) -> bool {
    matches!(p.kind, Kind::Mbr(7) | Kind::GptBasic)
        && boot[106..108] == [0, 0] && boot[110] == 1
        && u64::from_le_bytes(boot[64..72].try_into().unwrap()) == u64::from(p.first)
        && u64::from_le_bytes(boot[72..80].try_into().unwrap()) == u64::from(p.sectors)
        && p.sectors >= 24 && exfat_ro::parse_vbr(boot, p.first).is_some()
}

pub(super) fn commit(slot: u8, name: &[u16], payload: &[u8]) -> u32 {
    if scoped_writes_stopped() { return 0; }
    let lane = unsafe { &mut *STATE.0.get() };
    let raw = |lba, b: &mut [u8; 512]| unsafe {
        ohci::gate1_usb_msc_read_sec(lba, b.as_mut_ptr() as u32) == 1
    };
    if matches!(lane, Lane::Unchecked) {
        *lane = Lane::Retired;
        let Some(pin) = Pin::parse_exfat(PIN) else { return 0; };
        let Some(i) = fat_info() else { return 0; };
        if fat_live_generation() != Some(i.media_gen) { return 0; }
        let Some(scope) = pin.bind_checked(i.total_sectors, i.media_gen, raw, clean_geometry) else { return 0; };
        if fat_live_generation() != Some(i.media_gen) { return 0; }
        *lane = Lane::Armed(scope);
    }
    let Lane::Armed(scope) = *lane else { return 0; };
    let p = scope.partition();
    if slot != p.slot { return 0; }
    let alive = || {
        let g = fat_live_generation();
        fat_info().is_some_and(|i| scope.same_media(i.total_sectors, g))
    };
    if !alive() { *lane = Lane::Retired; stop_scoped_writes(); return 0; }
    let Some(i) = fat_info() else { *lane = Lane::Retired; stop_scoped_writes(); return 0; };
    let Some(vol) = exfat_ro::mount_slot_ro(i.total_sectors, slot, raw) else { *lane = Lane::Retired; stop_scoped_writes(); return 0; };
    let bad = Cell::new(false);
    let read = |lba, b: &mut [u8; 512]| {
        let ok = !bad.get() && scope.contains(lba) && raw(lba, b);
        if !ok { bad.set(true); }
        ok
    };
    let mut boot = [0; 512];
    let mut backup = [0; 512];
    if vol.part_lba != p.first || !read(p.first, &mut boot) || !read(p.first + 12, &mut backup)
        || !clean_geometry(p, &boot) || boot != backup
    { *lane = Lane::Retired; stop_scoped_writes(); return 0; }
    // Reverify both full boot regions, not just their primary VBRs.
    // Reuse one bounded 11-sector buffer on the private provider stack.
    let mut region = [0u8; 11 * 512];
    for start in [p.first, p.first + 12] {
        for (i, b) in region.chunks_exact_mut(512).enumerate() {
            let sector: &mut [u8; 512] = b.try_into().unwrap();
            if !read(start + i as u32, sector) { *lane = Lane::Retired; stop_scoped_writes(); return 0; }
        }
        let expected = exfat_ro::boot_checksum(&region).to_le_bytes();
        let mut check = [0; 512];
        if !read(start + 11, &mut check) || check.chunks_exact(4).any(|c| c != expected) {
            *lane = Lane::Retired;
            return 0;
        }
    }
    if exfat_ro::find_path(&vol, name, read).is_some() { return 0; }
    let enough = exfat_ro::free_clusters(&vol, read).is_some_and(|n|
        u64::from(n) >= (payload.len() as u64).div_ceil(u64::from(vol.sec_per_clus) * 512));
    if bad.get() || !alive() { *lane = Lane::Retired; stop_scoped_writes(); return 0; }
    if !enough { return 0; }

    *lane = Lane::Retired; // Any uncertain mutation or barrier is terminal.
    let write = |lba, b: &[u8; 512]| {
        let ok = !bad.get() && scope.contains(lba) && alive()
            && unsafe { ohci::gate1_usb_msc_write_sec(lba, b.as_ptr() as u32) == 1 };
        if !ok { bad.set(true); }
        ok
    };
    let flush = || !bad.get() && alive() && unsafe { ohci::gate1_usb_msc_flush() == 1 };
    if !exfat_transaction::commit(&vol, name, payload, read, write, flush)
        || bad.get() || !alive() { stop_scoped_writes(); return 0; }
    *lane = Lane::Armed(scope);
    1
}
