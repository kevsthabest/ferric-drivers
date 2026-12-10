//! Standalone Read-Only NTFS JLM (`NTFS.JLM`, DDB device ID `0xFD03`).
//!
//! Portable Stage F filesystem module: has ZERO dependency on `gate1-svc` or
//! OHCI hardware. All block I/O flows through the versioned `abi::fs_abi`
//! Ring-0 DDB service table exported by `FERRIC.JLM` (`0xFD01`) via JEMM's
//! native `INT 20h` dynamic-link mechanism.

#![cfg_attr(not(test), no_std)]
#![deny(warnings)]

pub mod ntfs_ro;
#[cfg(feature = "dos-redirector")]
mod dos_backend;
#[cfg(feature = "dos-redirector")]
mod redir;

use abi::fs_abi::{
    BLK_FLAG_EJECTED, BLK_FLAG_READY, BlkDevInfo, blk_abi_compatible,
};
use core::cell::UnsafeCell;

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

// Ring-0 JEMM INT 20h dynamic-linked imports provided by asm/ntfs_jlm.asm
// (pointing at FERRIC.JLM 0xFD01 DDB service table indices 0, 1, 2).
#[cfg(not(test))]
unsafe extern "C" {
    fn blk_abi_version() -> u32;
    fn blk_dev_info(out_lin: u32) -> u32;
    fn blk_read_sec(lba: u32, dst_lin: u32) -> u32;
}

#[cfg(test)]
unsafe fn blk_abi_version() -> u32 {
    abi::fs_abi::FERRIC_BLK_ABI_VERSION
}

#[cfg(test)]
unsafe fn blk_dev_info(_out_lin: u32) -> u32 {
    0
}

#[cfg(test)]
unsafe fn blk_read_sec(_lba: u32, _dst_lin: u32) -> u32 {
    0
}

struct NtfsScratch {
    rec: [u8; ntfs_ro::MAX_RECORD_SIZE as usize],
    indx: [u8; ntfs_ro::MAX_RECORD_SIZE as usize],
}

impl NtfsScratch {
    const fn new() -> Self {
        Self {
            rec: [0u8; ntfs_ro::MAX_RECORD_SIZE as usize],
            indx: [0u8; ntfs_ro::MAX_RECORD_SIZE as usize],
        }
    }
}

struct SyncScratch(UnsafeCell<NtfsScratch>);
unsafe impl Sync for SyncScratch {}

static NTFS_SCRATCH: SyncScratch = SyncScratch(UnsafeCell::new(NtfsScratch::new()));

#[inline]
fn scratch() -> &'static mut NtfsScratch {
    unsafe { &mut *NTFS_SCRATCH.0.get() }
}

struct NtfsModState {
    mounted_gen: u16,
    slot: u8,
    vol: Option<ntfs_ro::NtfsVolume>,
    file: Option<ntfs_ro::NtfsEntry>,
    file_pos: u64,
}

impl NtfsModState {
    const fn new() -> Self {
        Self {
            mounted_gen: 0,
            slot: 0,
            vol: None,
            file: None,
            file_pos: 0,
        }
    }

    fn clear(&mut self) {
        self.mounted_gen = 0;
        self.slot = 0;
        self.vol = None;
        self.file = None;
        self.file_pos = 0;
    }
}

struct SyncModState(UnsafeCell<NtfsModState>);
unsafe impl Sync for SyncModState {}

static NTFS_STATE: SyncModState = SyncModState(UnsafeCell::new(NtfsModState::new()));

#[inline]
fn state() -> &'static mut NtfsModState {
    unsafe { &mut *NTFS_STATE.0.get() }
}

fn core_read_sector(lba: u32, out: &mut [u8; 512]) -> bool {
    unsafe { blk_read_sec(lba, out.as_mut_ptr() as u32) != 0 }
}

/// Ensure the cached NTFS volume matches the core transport's live `media_gen`.
/// Re-mounts lazily on media insertion or swap; clears on eject or removal.
fn ensure_mounted(slot: u8) -> Option<ntfs_ro::NtfsVolume> {
    let mut info = BlkDevInfo::empty();
    let ok = unsafe { blk_dev_info(&mut info as *mut BlkDevInfo as u32) };
    if ok == 0
        || (info.flags & BLK_FLAG_READY) == 0
        || (info.flags & BLK_FLAG_EJECTED) != 0
        || info.sector_size != 512
    {
        state().clear();
        return None;
    }
    let st = state();
    if st.mounted_gen == info.media_gen && st.slot == slot && st.vol.is_some() {
        return st.vol;
    }
    st.clear();
    let sc = scratch();
    let vol = if slot == 0 {
        ntfs_ro::mount_volume(&mut sc.rec, info.total_sectors, core_read_sector)
    } else {
        ntfs_ro::mount_slot(&mut sc.rec, info.total_sectors, slot, core_read_sector)
    };
    st.slot = slot;
    st.vol = vol;
    st.mounted_gen = info.media_gen;
    vol
}

/// Tiny ASCII formatter writing into a caller-provided DOS buffer.
struct AsciiOut<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> AsciiOut<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn push_byte(&mut self, b: u8) {
        if self.pos < self.buf.len() {
            self.buf[self.pos] = b;
            self.pos += 1;
        }
    }

    fn push_bytes(&mut self, s: &[u8]) {
        for &b in s {
            self.push_byte(b);
        }
    }

    fn push_u64(&mut self, mut v: u64) {
        if v == 0 {
            self.push_byte(b'0');
            return;
        }
        let mut tmp = [0u8; 20];
        let mut n = 0usize;
        while v > 0 {
            tmp[n] = b'0' + (v % 10) as u8;
            v /= 10;
            n += 1;
        }
        while n > 0 {
            n -= 1;
            self.push_byte(tmp[n]);
        }
    }
}

fn push_utf16_ascii(w: &mut AsciiOut, name: &[u16]) {
    for &ch in name {
        if (0x20..0x7F).contains(&ch) {
            w.push_byte(ch as u8);
        } else {
            w.push_byte(b'?');
        }
    }
}

/// Called from `DllMain` (`DLL_PROCESS_ATTACH`): verify core block transport
/// `0xFD01` exposes a compatible `abi::fs_abi` version (>= 1.0, same major).
/// Returns `1` on compatible core, `0` to abort module load cleanly.
#[unsafe(no_mangle)]
pub extern "C" fn ntfs_jlm_init() -> u32 {
    state().clear();
    let ver = unsafe { blk_abi_version() };
    if blk_abi_compatible(ver, 1, 0) { 1 } else { 0 }
}

/// Reject pointers into IVT/BDA (`< 0x0500`) or above conventional memory (`> 0xA0000`).
#[inline]
const fn is_valid_dos_buf(lin: u32, len: u32) -> bool {
    if lin < 0x0500 || len == 0 {
        return false;
    }
    match lin.checked_add(len) {
        Some(end) => end <= 0x000A_0000,
        None => false,
    }
}

/// V86 API `AX=0x0032` (`NTFS.COM` with no args): format NTFS volume summary +
/// root directory listing into `dst_lin[..cap]`. Returns bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ntfs_jlm_dir(dst_lin: u32, cap: u32) -> u32 {
    if !is_valid_dos_buf(dst_lin, cap) {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(dst_lin as *mut u8, cap as usize) };
    let mut w = AsciiOut::new(slice);
    let mut info = BlkDevInfo::empty();
    if unsafe { blk_dev_info(&mut info as *mut BlkDevInfo as u32) } == 0
        || (info.flags & BLK_FLAG_READY) == 0
        || (info.flags & BLK_FLAG_EJECTED) != 0
        || info.sector_size != 512
    {
        return 0;
    }
    let Some(vol) = ensure_mounted(0) else {
        w.push_bytes(b"NTFS: NO-NTFS\r\n");
        return w.pos as u32;
    };
    w.push_bytes(b"NTFS: label \"");
    push_utf16_ascii(&mut w, &vol.label[..vol.label_len as usize]);
    w.push_bytes(b"\" serial ");
    w.push_u64(vol.serial);
    let sc = scratch();
    if let Some(free) = ntfs_ro::free_clusters(&vol, &mut sc.rec, core_read_sector) {
        w.push_bytes(b" free ");
        w.push_u64(free);
        w.push_bytes(b" clusters");
    }
    w.push_bytes(b"\r\n");
    ntfs_ro::for_each_dir_entry(
        &vol,
        ntfs_ro::ROOT_RECORD,
        &mut sc.rec,
        &mut sc.indx,
        core_read_sector,
        |entry| {
            w.push_bytes(b"  ");
            push_utf16_ascii(&mut w, &entry.name[..entry.name_len as usize]);
            if entry.is_dir {
                w.push_bytes(b" <DIR>\r\n");
            } else {
                w.push_bytes(b" ");
                w.push_u64(entry.data_len);
                w.push_bytes(b" B\r\n");
            }
            w.pos + 32 < w.buf.len()
        },
    );
    w.pos as u32
}

// A suffix-less or malformed explicit selector is an error, never a
// fallback. DOS forbids colons in a pathname component, so ordinary
// names starting with @ (and containing no colon) remain ordinary names.
fn select_path(path: &[u16]) -> Option<(u8, &[u16])> {
    if path.first() != Some(&u16::from(b'@')) { return Some((0, path)); }
    let Some(colon) = path.iter().position(|&ch| ch == u16::from(b':')) else {
        return Some((0, path));
    };
    if !(2..=4).contains(&colon) || colon + 1 == path.len() { return None; }
    let mut slot = 0u16;
    for &ch in &path[1..colon] {
        if !(48..=57).contains(&ch) { return None; }
        slot = slot * 10 + ch - 48;
    }
    (1..=128).contains(&slot).then_some((slot as u8, &path[colon + 1..]))
}

/// V86 API `AX=0x0033` (`NTFS.COM <path>`): open NUL-terminated ASCII path at
/// `name_lin` on the NTFS volume. Returns `1` if found, `0` otherwise.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ntfs_jlm_open(name_lin: u32) -> u32 {
    // A failed open must not leave the previous partition's file readable.
    state().file = None;
    state().file_pos = 0;
    if !is_valid_dos_buf(name_lin, 256) {
        return 0;
    }
    let mut path_utf16 = [0u16; 256];
    let mut len = 0usize;
    let src = name_lin as *const u8;
    while len < path_utf16.len() {
        let b = unsafe { core::ptr::read_volatile(src.add(len)) };
        if b == 0 {
            break;
        }
        path_utf16[len] = b as u16;
        len += 1;
    }
    if len == 0 || len == path_utf16.len() {
        return 0;
    }
    let Some((slot, path)) = select_path(&path_utf16[..len]) else { return 0; };
    let Some(vol) = ensure_mounted(slot) else { return 0; };
    let sc = scratch();
    let entry = ntfs_ro::find_path(
        &vol,
        path,
        &mut sc.rec,
        &mut sc.indx,
        core_read_sector,
    );
    let st = state();
    match entry {
        Some(e) if !e.is_dir => {
            st.file = Some(e);
            st.file_pos = 0;
            1
        }
        _ => {
            st.file = None;
            st.file_pos = 0;
            0
        }
    }
}

// Expose EOF only at the advertised end. The parser can return partial
// bytes when an underlying sector read fails; never publish such a chunk.
fn complete_chunk(pos: u64, len: u64, mut read: impl FnMut(usize) -> usize) -> Option<usize> {
    let expected = core::cmp::min(len.checked_sub(pos)?, 512) as usize;
    if expected == 0 {
        return Some(0);
    }
    (read(expected) == expected).then_some(expected)
}

/// V86 API `AX=0x0034` (`NTFS.COM`): read next up-to-512-byte chunk of the
/// opened NTFS file into `dst_lin`. Returns bytes read (`0` = EOF, `0xFFFF` = error).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ntfs_jlm_read_chunk(dst_lin: u32) -> u32 {
    if !is_valid_dos_buf(dst_lin, 512) {
        return 0xFFFF;
    }
    let slot = state().slot;
    let Some(vol) = ensure_mounted(slot) else {
        return 0xFFFF;
    };
    let (entry, pos) = {
        let st = state();
        let Some(e) = st.file else {
            return 0xFFFF;
        };
        (e, st.file_pos)
    };
    let mut buf = [0u8; 512];
    let result = complete_chunk(pos, entry.data_len, |expected| {
        let sc = scratch();
        ntfs_ro::read_entry_data(
            &vol, &entry, pos, &mut buf[..expected], &mut sc.rec, core_read_sector,
        )
    });
    let n = match result {
        Some(0) => {
            state().file = None;
            return 0;
        }
        Some(n) => n,
        None => {
            state().file = None;
            return 0xFFFF;
        }
    };
    unsafe {
        core::ptr::copy_nonoverlapping(buf.as_ptr(), dst_lin as *mut u8, n);
    }
    state().file_pos = pos + n as u64;
    n as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_path_requires_a_valid_explicit_slot() {
        fn select(s: &str) -> Option<(u8, String)> {
            select_path(&s.encode_utf16().collect::<Vec<_>>())
                .map(|(n, p)| (n, String::from_utf16(p).unwrap()))
        }
        assert_eq!(select("TEST.TXT"), Some((0, "TEST.TXT".into())));
        assert_eq!(select("@128:TEST.TXT"), Some((128, "TEST.TXT".into())));
        assert_eq!(select("@NOTE.TXT"), Some((0, "@NOTE.TXT".into())));
        for s in ["@0:TEST.TXT", "@129:TEST.TXT", "@:TEST.TXT", "@1:", "@B:TEST.TXT"] {
            assert_eq!(select(s), None);
        }
    }

    #[test]
    fn eof_is_distinct_from_failed_or_partial_storage_read() {
        assert_eq!(complete_chunk(1025, 1025, |_| panic!("read beyond EOF")), Some(0));
        assert_eq!(complete_chunk(1026, 1025, |_| panic!("invalid offset")), None);
        assert_eq!(complete_chunk(0, 1025, |_| 0), None);
        assert_eq!(complete_chunk(512, 1025, |_| 1), None);
        assert_eq!(complete_chunk(512, 1025, |n| n), Some(512));
        assert_eq!(complete_chunk(1024, 1025, |n| n), Some(1));
    }

    #[test]
    fn ntfs_jlm_init_accepts_compatible_core_abi() {
        assert_eq!(ntfs_jlm_init(), 1);
    }
}
