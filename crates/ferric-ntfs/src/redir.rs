// SPDX-License-Identifier: GPL-2.0-only
//! Common read-only FreeDOS INT 2Fh request core for USB filesystems.
//! Filesystem-specific operations are isolated in the selected backend.
use super::{dos_backend as fs, blk_dev_info, BlkDevInfo};
use abi::fs_abi::{BLK_FLAG_EJECTED, BLK_FLAG_MEDIA_CHANGED, BLK_FLAG_READY};
use core::cell::UnsafeCell;
use fs::{Entry, Volume};

pub fn dos_name_83(name: &[u16]) -> Option<[u8; 11]> {
    let mut out = [b' '; 11];
    let mut base = 0usize; // chars stored in the base field
    let mut ext = 0usize; // chars stored in the extension field
    let mut in_ext = false;
    for &ch in name {
        if ch == b'.' as u16 {
            if in_ext || base == 0 {
                return None; // second dot, or a leading dot: not 8.3
            }
            in_ext = true;
            continue;
        }
        if !(0x21..=0x7E).contains(&ch) {
            return None; // space, control, DEL, or non-ASCII
        }
        let c = ch as u8;
        // Characters DOS forbids in filenames (the set truename's
        // DirChar rejects on the way in, mirrored on the way out).
        if matches!(
            c,
            b'"' | b'*' | b'+' | b',' | b'/' | b':' | b';' | b'<' | b'=' | b'>' | b'?' | b'['
                | b'\\' | b']' | b'|'
        ) {
            return None;
        }
        let up = if c.is_ascii_lowercase() {
            c - b'a' + b'A'
        } else {
            c
        };
        if in_ext {
            if ext >= 3 {
                return None;
            }
            out[8 + ext] = up;
            ext += 1;
        } else {
            if base >= 8 {
                return None;
            }
            out[base] = up;
            base += 1;
        }
    }
    if base == 0 {
        return None;
    }
    Some(out)
}

/// The kernel's own wildcard rule (`fcmp_wild` in kernel/fatfs.c): a
/// '?' in the pattern matches any single byte, everything else must be
/// byte-equal. '*' never reaches this function — truename has already
/// expanded it into a run of '?' inside PriPathName.
pub fn fcb_match(pat: &[u8; 11], name: &[u8; 11]) -> bool {
    for i in 0..11 {
        if pat[i] != b'?' && pat[i] != name[i] {
            return false;
        }
    }
    true
}

/// The kernel's attribute test for a search (dos_findnext in
/// kernel/fatdir.c), mirrored so a redirected drive answers exactly
/// like a local one: read-only and archive bits never exclude an entry;
/// a search whose only special bit is the volume label matches labels
/// and nothing else.
pub fn attr_matches(attr_srch: u8, entry_attr: u8) -> bool {
    let srch = attr_srch & !(ATTR_READONLY | ATTR_ARCHIVE | ATTR_DEVICE);
    if srch == ATTR_VOLID {
        return entry_attr & ATTR_VOLID != 0;
    }
    (srch ^ 0xFF) & (ATTR_DIR | ATTR_SYSTEM | ATTR_HIDDEN | ATTR_VOLID) & entry_attr == 0
}

/// Split a fully qualified DOS path ("E:\GAMES\DOOM.TXT") into the
/// directory part including the drive ("E:\GAMES") and the final
/// component ("DOOM.TXT"). The directory of a root-level name is "E:\".
pub fn split_path(path: &[u8]) -> (&[u8], &[u8]) {
    let mut last = 0usize;
    for (i, &c) in path.iter().enumerate() {
        if c == b'\\' || c == b'/' {
            last = i;
        }
    }
    if last == 0 {
        (path, &path[path.len()..])
    } else if last == 2 && path.len() >= 2 && path[1] == b':' {
        (&path[..3], &path[3..])
    } else {
        (&path[..last], &path[last + 1..])
    }
}

// FreeDOS 2046 WITHFAT32 request adapter. No arbitrary kernel probing.
const SDA_DTA: u32 = 0x00c;
const SDA_PATH: u32 = 0x09e;
const SDA_DM: u32 = 0x19e;
const SDA_DIR: u32 = 0x1b3;
const SDA_FCB: u32 = 0x22b;
const SDA_ATTR: u32 = 0x24d;
const SDA_MODE: u32 = 0x24e;
const SDA_EXT_ACTION: u32 = 0x2dd;
const SDA_EXT_MODE: u32 = 0x2e1;
const SDA_END: u32 = 0x2e3;
const SFT_COUNT: u32 = 0;
const SFT_ATTR: u32 = 4;
const SFT_FLAGS: u32 = 5;
const SFT_SIZE: u32 = 0x11;
const SFT_POS: u32 = 0x15;
const SFT_PSP: u32 = 0x31;
const SFT_LEN: u32 = 0x33;
const ATTR_READONLY: u8 = 1;
const ATTR_HIDDEN: u8 = 2;
const ATTR_SYSTEM: u8 = 4;
const ATTR_VOLID: u8 = 8;
const ATTR_DIR: u8 = 0x10;
const ATTR_ARCHIVE: u8 = 0x20;
const ATTR_DEVICE: u8 = 0x40;
const REQ_LEN: u32 = 0x1c;
const MAX_OPEN: usize = 12;
#[cfg(all(feature = "qemu-create-fixture", not(feature = "dos-redirector")))]
#[path = "../../ferric-exfat-usb/src/create_fixture.rs"]
mod create_fixture;

fn range(address: u32, bytes: u32) -> bool {
    address >= 0x500 && address.checked_add(bytes).is_some_and(|end| end <= 0xa0000)
}
fn overlap(a: u32, n: u32, b: u32, m: u32) -> bool { a < b + m && b < a + n }

// Only called after validating the full enclosing DOS allocation range.
fn get8(p: u32) -> u8 { unsafe { core::ptr::read(p as *const u8) } }
fn get16(p: u32) -> u16 { unsafe { core::ptr::read_unaligned(p as *const u16) } }
fn get32(p: u32) -> u32 { unsafe { core::ptr::read_unaligned(p as *const u32) } }
fn put8(p: u32, v: u8) { unsafe { core::ptr::write(p as *mut u8, v) } }
fn put16(p: u32, v: u16) { unsafe { core::ptr::write_unaligned(p as *mut u16, v) } }
fn put32(p: u32, v: u32) { unsafe { core::ptr::write_unaligned(p as *mut u32, v) } }
fn copy(p: u32, b: &[u8]) {
    unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), p as *mut u8, b.len()); }
}

struct Req { p: u32, sda: u32, x: u32, cds: u32, drive: u8 }
impl Req {
    fn finish(&self, ax: u16, flags: u16) { put16(self.p, ax); put16(self.p + 0x10, flags); }
    fn fail(&self, n: u16) { self.finish(n, 3); }
    fn ok(&self, n: u16) { put16(self.p + 4, n); self.finish(0, 2); }
    fn sft(&self) -> bool {
        range(self.x, SFT_LEN) && !overlap(self.x, SFT_LEN, self.p, REQ_LEN)
            && !overlap(self.x, SFT_LEN, self.sda, SDA_END)
            && !overlap(self.x, SFT_LEN, self.cds, 88)
            && get16(self.x + SFT_FLAGS) & 0x803f == 0x8000 | u16::from(self.drive)
    }
}
fn far(seg: u16, off: u16) -> u32 { (u32::from(seg) << 4) + u32::from(off) }
fn path(sda: u32, buf: &mut [u8; 128]) -> Option<&[u8]> {
    for i in 0..buf.len() {
        let c = get8(sda + SDA_PATH + i as u32);
        if c == 0 { return Some(&buf[..i]); }
        buf[i] = c;
    }
    None
}
fn ours(p: &[u8], drive: u8) -> bool {
    p.len() >= 2 && p[0].to_ascii_uppercase() == b'A' + drive && p[1] == b':'
}

#[derive(Clone, Copy)]
struct Open { addr: u32, psp: u16, entry: Entry }
struct Binding {
    volume: Volume,
    generation: u16,
    capacity: u32,
    drive: u8,
    retired: bool,
    opens: [Option<Open>; MAX_OPEN],
    #[cfg(all(feature = "qemu-create-fixture", not(feature = "dos-redirector")))]
    slot: u8,
    #[cfg(all(feature = "qemu-create-fixture", not(feature = "dos-redirector")))]
    pending: create_fixture::Pending,
}
struct State(UnsafeCell<Option<Binding>>);
// The Jemm V86 dispatcher serializes all calls with interrupts disabled.
unsafe impl Sync for State {}
static BIND: State = State(UnsafeCell::new(None));
fn binding() -> &'static mut Option<Binding> { unsafe { &mut *BIND.0.get() } }

fn dev_info() -> Option<BlkDevInfo> {
    let mut d = BlkDevInfo::empty();
    let ok = unsafe { blk_dev_info((&mut d as *mut BlkDevInfo) as u32) };
    (ok == 1 && d.sector_size == 512 && d.total_sectors != 0
        && d.flags & (BLK_FLAG_READY | BLK_FLAG_EJECTED | BLK_FLAG_MEDIA_CHANGED)
            == BLK_FLAG_READY).then_some(d)
}
fn ready(b: &mut Binding) -> bool {
    if !dev_info().is_some_and(|d| d.media_gen == b.generation && d.total_sectors == b.capacity) {
        b.retired = true;
    }
    !b.retired
}
#[unsafe(no_mangle)]
pub extern "C" fn ntfs_redir_attach(arg: u32) -> u32 {
    let drive = arg as u8;
    let slot = (arg >> 8) as u8;
    if arg > 0xffff || !(2..26).contains(&drive) || !(1..=128).contains(&slot) || binding().is_some() {
        return 0;
    }
    let Some(info) = dev_info() else { return 0; };
    let Some(volume) = fs::mount(info.total_sectors, slot) else {
        return 0;
    };
    let mut b = Binding { volume, generation: info.media_gen, capacity: info.total_sectors, drive,
        retired: false, opens: [None; MAX_OPEN],
        #[cfg(all(feature = "qemu-create-fixture", not(feature = "dos-redirector")))]
        slot,
        #[cfg(all(feature = "qemu-create-fixture", not(feature = "dos-redirector")))]
        pending: create_fixture::Pending::empty(),
    };
    if !ready(&mut b) { return 0; }
    *binding() = Some(b);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn ntfs_redir_attached() -> u32 { u32::from(binding().is_some()) }

fn entry(vol: &Volume, p: &[u8]) -> Option<Entry> {
    let mut wide = [0u16; 128];
    let p = p.get(2..)?;
    for (word, &b) in wide.iter_mut().zip(p) { *word = u16::from(b); }
    fs::find(vol, &wide[..p.len()])
}
fn attrs(e: &Entry) -> u8 { ATTR_READONLY | if e.is_dir { ATTR_DIR } else { ATTR_ARCHIVE } }
fn name(e: &Entry) -> Option<[u8; 11]> {
    (!e.name_truncated).then(|| dos_name_83(&e.name[..e.name_len as usize])).flatten()
}
fn open(req: &Req, b: &mut Binding, p: &[u8], extended: bool) {
    if extended {
        // Existing-only read mode. Refuse create-if-missing/truncate.
        if get16(req.sda + SDA_EXT_MODE) & 7 != 0 || get16(req.sda + SDA_EXT_ACTION) != 1 {
            return req.fail(5);
        }
    } else if get8(req.sda + SDA_MODE) & 7 != 0 { return req.fail(5); }
    let sft = req.x;
    if !range(sft, SFT_LEN) || overlap(sft, SFT_LEN, req.p, REQ_LEN)
        || overlap(sft, SFT_LEN, req.sda, SDA_END) || overlap(sft, SFT_LEN, req.cds, 88)
    { return req.fail(6); }
    let Some(e) = entry(&b.volume, p).filter(|e| !e.is_dir && e.data_len <= u64::from(u32::MAX))
    else { return req.fail(2); };
    let Some(short) = name(&e) else { return req.fail(2); };
    if b.opens.iter().flatten().any(|r| r.addr == sft) { return req.fail(6); }
    let Some(free) = b.opens.iter_mut().find(|r| r.is_none()) else { return req.fail(4); };
    *free = Some(Open { addr: sft, psp: get16(sft + SFT_PSP), entry: e });
    put8(sft + SFT_ATTR, attrs(&e));
    put16(sft + SFT_FLAGS, 0x8040 | u16::from(req.drive));
    put16(sft + 0xd, 0);
    put16(sft + 0xf, 0x21); // no invented NTFS timestamp conversion for now
    put32(sft + SFT_SIZE, e.data_len as u32);
    put32(sft + SFT_POS, 0);
    copy(sft + 0x20, &short);
    req.ok(u16::from(extended));
}
fn read(req: &Req, b: &mut Binding, e: Entry) {
    let dta = far(get16(req.sda + SDA_DTA + 2), get16(req.sda + SDA_DTA));
    let pos = u64::from(get32(req.x + SFT_POS));
    let count = u32::from(get16(req.p + 4)).min(e.data_len.saturating_sub(pos) as u32);
    if count == 0 { return req.ok(0); }
    if !range(dta, count) || overlap(dta, count, req.p, REQ_LEN)
        || overlap(dta, count, req.sda, SDA_END) || overlap(dta, count, req.x, SFT_LEN)
        || overlap(dta, count, req.cds, 88)
    { return req.fail(5); }
    let mut buf = [0; 512];
    let mut done = 0;
    while done < count {
        let n = (count - done).min(512) as usize;
        let got = fs::read(&b.volume, &e, pos + u64::from(done), &mut buf[..n]);
        if got != n || !ready(b) {
            b.retired = true;
            return req.fail(30);
        }
        copy(dta + done, &buf[..n]);
        done += n as u32;
    }
    put32(req.x + SFT_POS, pos as u32 + done);
    req.ok(done as u16);
}
fn fill_dir(req: &Req, short: &[u8; 11], attr: u8, bytes: u32) {
    let dir = req.sda + SDA_DIR;
    copy(dir, &[0; 32]);
    copy(dir, short);
    put8(dir + 11, attr);
    put16(dir + 0x18, 0x21);
    put32(dir + 0x1c, bytes);
}
fn find(req: &Req, vol: &Volume, first_path: Option<&[u8]>) {
    let dm = if first_path.is_some() { req.sda + SDA_DM } else { req.x };
    if !range(dm, 21) || overlap(dm, 21, req.p, REQ_LEN)
        || overlap(dm, 21, req.cds, 88)
    { return req.fail(18); }
    let mut pattern = [0; 11];
    let (dir, mask, resume);
    if let Some(p) = first_path {
        let (part, _) = split_path(p);
        dir = if part.len() <= 3 { fs::root(vol) } else {
            let Some(record) = entry(vol, part).filter(|e| e.is_dir)
                .and_then(|e| fs::dir(&e)) else { return req.fail(3); };
            record
        };
        for (i, v) in pattern.iter_mut().enumerate() { *v = get8(req.sda + SDA_FCB + i as u32); }
        mask = get8(req.sda + SDA_ATTR);
        resume = 0;
        put8(dm, 0xc0 | req.drive);
        copy(dm + 1, &pattern);
        put8(dm + 12, mask);
        put16(dm + 13, 0);
        put32(dm + 15, dir);
        put8(dm + 19, 0);
        if mask & !(ATTR_READONLY | ATTR_ARCHIVE | ATTR_DEVICE) == ATTR_VOLID {
            let mut label = [b' '; 11];
            if vol.label_len == 0 || vol.label_len > 11 { return req.fail(18); }
            for (i, out) in label.iter_mut().enumerate().take(vol.label_len as usize) {
                let ch = vol.label[i];
                if !(0x20..=0x7e).contains(&ch) { return req.fail(18); }
                *out = ch as u8;
            }
            put8(dm + 19, 1);
            fill_dir(req, &label, ATTR_VOLID, 0);
            return req.ok(0);
        }
    } else {
        if get8(dm) != 0xc0 | req.drive { return; }
        if get8(dm + 19) != 0 { return req.fail(18); }
        for (i, v) in pattern.iter_mut().enumerate() { *v = get8(dm + 1 + i as u32); }
        mask = get8(dm + 12);
        resume = get16(dm + 13);
        dir = get32(dm + 15);
    }
    let mut seen = 0u16;
    let mut hit = None;
    fs::each(vol, dir, |e| {
        if seen == u16::MAX { return false; }
        seen += 1;
        if seen > resume && e.data_len <= u64::from(u32::MAX)
            && attr_matches(mask, attrs(e)) {
            if let Some(short) = name(e).filter(|n| fcb_match(&pattern, n)) {
                hit = Some((short, attrs(e), e.data_len as u32));
                return false;
            }
        }
        true
    });
    put16(dm + 13, seen);
    let Some((short, attr, size)) = hit else { return req.fail(18); };
    fill_dir(req, &short, attr, size);
    req.ok(0);
}

#[unsafe(no_mangle)]
pub extern "C" fn ntfs_redir_call(p: u32) -> u32 {
    if !range(p, REQ_LEN) { return 0; }
    put16(p + 0x10, 0); // chain by default
    let Some(b) = binding().as_mut() else { return 0; };
    let sda = far(get16(p + 0x12), get16(p + 0x14));
    let x = far(get16(p + 0x0e), get16(p + 0x0a));
    let cds = far(get16(p + 0x16), get16(p + 0x18));
    let drive = get8(p + 0x1a);
    if drive != b.drive || !range(sda, SDA_END) || !range(cds, 88)
        || overlap(p, REQ_LEN, sda, SDA_END) || overlap(p, REQ_LEN, cds, 88)
        || overlap(sda, SDA_END, cds, 88)
        || get8(cds) != b'A' + drive || get16(cds + 67) & 0xc000 != 0xc000
    { return 0; }
    let req = Req { p, sda, x, cds, drive };
    let verb = get16(p);
    let mut pathbuf = [0; 128];
    let pr = path(sda, &mut pathbuf).filter(|p| ours(p, drive));
    #[cfg(all(feature = "qemu-create-fixture", not(feature = "dos-redirector")))]
    {
        if matches!(verb, 0x1106..=0x110b | 0x1121) && req.sft()
            && create_fixture::handles(&req, b, verb) { return 0; }
        if let Some(own_path) = pr {
            if verb == 0x1117 || (verb == 0x112e && get16(sda + SDA_EXT_MODE) & 7 != 0) {
                create_fixture::create(&req, b, own_path, verb == 0x112e);
                return 0;
            }
        }
        if verb == 0x111d { b.pending.discard(None); }
        if verb == 0x1122 { b.pending.discard(Some(get16(p + 0x0c))); }
    }
    match verb {
        0x1100 => req.finish(0x11ff, 2),
        0x1106..=0x110b | 0x1121 if req.sft() => {
            let index = b.opens.iter().position(|o| o.is_some_and(|r| r.addr == x));
            if matches!(verb, 0x1109..=0x110b) { req.fail(5); }
            else if verb == 0x1106 {
                let n = get16(x + SFT_COUNT).saturating_sub(1);
                put16(x + SFT_COUNT, n);
                if let Some(i) = index {
                    if n == 0 { b.opens[i] = None; }
                }
                req.ok(0);
            } else if let Some(i) = index.filter(|_| ready(b)) {
                if verb == 0x1108 { read(&req, b, b.opens[i].unwrap().entry); }
                else if verb == 0x1121 {
                    // FreeDOS handles normal seek internally; this verb is SEEK_END.
                    let delta = ((u32::from(get16(p+4)) << 16) | u32::from(get16(p+6))) as i32;
                    let end = b.opens[i].unwrap().entry.data_len as i64 + i64::from(delta);
                    if let Ok(pos) = u32::try_from(end) {
                        put16(p + 6, (pos >> 16) as u16);
                        req.finish(pos as u16, 2);
                    } else { req.fail(1); }
                } else { req.ok(0); }
            } else { req.fail(6); }
        }
        0x1101 | 0x1103 | 0x110e | 0x1111 | 0x1113 | 0x1117 | 0x1118 if pr.is_some() => req.fail(5),
        0x1105 | 0x110f | 0x1116 | 0x111b | 0x112e if pr.is_some() => {
            let pr = pr.unwrap();
            if !ready(b) { req.fail(3); }
            else if matches!(verb, 0x1116 | 0x112e) { open(&req, b, pr, verb == 0x112e); }
            else if verb == 0x111b { find(&req, &b.volume, Some(pr)); }
            else if verb == 0x1105 {
                if pr.len() <= 3 || entry(&b.volume, pr).is_some_and(|e| e.is_dir) { req.ok(0); }
                else { req.fail(3); }
            } else if pr.len() <= 3 { req.finish(u16::from(ATTR_DIR), 2); }
            else if let Some(e) = entry(&b.volume, pr) { req.finish(u16::from(attrs(&e)), 2); }
            else { req.fail(2); }
        }
        0x111c if range(x, 21) && get8(x) == 0xc0 | drive => {
            if ready(b) { find(&req, &b.volume, None); } else { req.fail(18); }
        }
        0x110c if x == cds => {
            if ready(b) {
                put16(p+2, b.volume.cluster_count.min(65535) as u16);
                put16(p+4, 512);
                // This volume is mounted read-only: zero allocatable clusters to DOS.
                put16(p+6, 0);
                req.finish(b.volume.sec_per_clus.min(65535) as u16, 2);
            } else { req.fail(3); }
        }
        0x111d => { b.opens.fill(None); }
        0x1122 => {
            let psp = get16(p + 0x0c);
            for o in &mut b.opens { if o.is_some_and(|r| r.psp == psp) { *o = None; } }
        }
        _ => {}
    }
    0
}
