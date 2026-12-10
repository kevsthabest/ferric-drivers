// SPDX-License-Identifier: GPL-2.0-only
//! One buffered root file for the standalone DOS write rehearsal only.
use super::*;
use abi::dos_create_name::{self, MAX_CREATE_BYTES as CAPACITY};
use core::cell::UnsafeCell;
// One request at a time, serialized by the CLI V86 bridge. Keep this
// out of Binding so installing an empty binding never consumes 16 KiB of stack.
struct Buffer(UnsafeCell<[u8; CAPACITY]>);
unsafe impl Sync for Buffer {}
static BUF: Buffer = Buffer(UnsafeCell::new([0; CAPACITY]));

pub(super) struct Pending {
    addr: u32,
    psp: u16,
    length: usize,
    failed: bool,
    name: [u8; 12],
}
impl Pending {
    pub(super) const fn empty() -> Self {
        Self { addr: 0, psp: 0, length: 0, failed: false, name: [0; 12] }
    }
    pub(super) fn discard(&mut self, psp: Option<u16>) {
        if psp.is_none_or(|v| self.psp == v) { self.addr = 0; }
    }
}

pub(super) fn create(req: &Req, b: &mut Binding, path: &[u8], extended: bool) {
    let actual = path.get(2..).map(|p| p.strip_prefix(b"\\").unwrap_or(p));
    let Some(name) = actual.and_then(dos_create_name::parse) else { return req.fail(5); };
    if b.pending.addr != 0 || (!cfg!(feature = "native-exfat-candidate") && b.slot != 2)
        || (extended && get16(req.sda + SDA_EXT_ACTION) & 0xf0 != 0x10)
        || entry(&b.volume, path).is_some() || !ready(b)
    { return req.fail(5); }
    let x = req.x;
    if !range(x, SFT_LEN) || overlap(x, SFT_LEN, req.p, REQ_LEN)
        || overlap(x, SFT_LEN, req.sda, SDA_END) || overlap(x, SFT_LEN, req.cds, 88)
        || b.opens.iter().flatten().any(|r| r.addr == x)
    { return req.fail(6); }
    b.pending.addr = x;
    b.pending.psp = get16(x + SFT_PSP);
    b.pending.length = 0;
    b.pending.failed = false;
    b.pending.name = name.ascii;
    put8(x + SFT_ATTR, ATTR_ARCHIVE);
    put16(x + SFT_FLAGS, 0x8040 | u16::from(req.drive));
    put16(x + 0xd, 0);
    put16(x + 0xf, 0x21);
    put32(x + SFT_POS, 0);
    put32(x + SFT_SIZE, 0);
    copy(x + 0x20, &name.fcb);
    req.ok(if extended { 2 } else { 0 });
}

pub(super) fn handles(req: &Req, b: &mut Binding, verb: u16) -> bool {
    if req.x != b.pending.addr || b.pending.addr == 0 || get16(req.x + SFT_PSP) != b.pending.psp {
        return false;
    }
    let sft = req.x;
    let data = unsafe { &mut *BUF.0.get() };
    match verb {
        0x1109 => {
            let dta = far(get16(req.sda + SDA_DTA + 2), get16(req.sda + SDA_DTA));
            let pos = get32(sft + SFT_POS) as usize;
            let n = usize::from(get16(req.p + 4));
            let end = pos.checked_add(n).filter(|&end| end <= CAPACITY);
            // DOS CX=0 truncates or extends to the current SFT position.
            // FreeCOM COPY seeks to the final length and does a zero-count
            // write before seeking back to start. Model this in memory only.
            if n == 0 && pos <= CAPACITY && !b.pending.failed && ready(b) {
                if pos > b.pending.length { data[b.pending.length..pos].fill(0); }
                b.pending.length = pos;
                put32(sft + SFT_SIZE, pos as u32);
                req.ok(0);
                return true;
            }
            if !ready(b) || b.pending.failed || n == 0 || pos > b.pending.length
                || end.is_none() || !range(dta, n as u32)
                || overlap(dta, n as u32, req.p, REQ_LEN) || overlap(dta, n as u32, req.sda, SDA_END)
                || overlap(dta, n as u32, sft, SFT_LEN) || overlap(dta, n as u32, req.cds, 88)
            {
                b.pending.failed = true; // No prefix may commit after a failed request.
                req.fail(29);
            } else {
                let end = end.unwrap();
                unsafe { core::ptr::copy_nonoverlapping(dta as *const u8,
                    data[pos..end].as_mut_ptr(), n); }
                b.pending.length = end.max(b.pending.length);
                put32(sft + SFT_POS, end as u32);
                put32(sft + SFT_SIZE, b.pending.length as u32);
                req.ok(n as u16);
            }
        }
        0x1106 => {
            let count = get16(sft + SFT_COUNT).saturating_sub(1);
            put16(sft + SFT_COUNT, count);
            if count != 0 { req.ok(0); return true; }
            b.pending.addr = 0;
            if b.pending.failed || b.pending.length == 0 || !ready(b) {
                req.fail(29);
            } else if !crate::commit_fixture(&data[..b.pending.length], &b.pending.name, b.slot) {
                b.retired = true;
                req.fail(29);
            } else {
                req.ok(0);
            }
        }
        // Commit-to-disk on DOS close only. Never acknowledge an explicit
        // mid-stream sync that hasn't persisted the buffered file.
        0x1107 => req.fail(1),
        _ => req.fail(5),
    }
    true
}
