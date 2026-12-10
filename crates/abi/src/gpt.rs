//! Bounded, read-only GPT 1.0 partition discovery over 512-byte sectors.
//! This first reader accepts the standard 128 x 128-byte entry layout and
//! verifies the primary header and array. It never falls back to hybrid MBR
//! entries or repairs a damaged table. Backup recovery and wider LBAs are
//! separate features.

const ENTRIES: usize = 128;
pub const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44,
    0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span {
    pub first: u32,
    pub last: u32,
}

const EMPTY: Span = Span { first: 0, last: 0 };

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    ProtectiveMbr,
    Header,
    Layout,
    Entry,
    Checksum,
    Read,
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b[off..off + 8].try_into().unwrap())
}

fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

pub fn has_protective_entry(mbr: &[u8; 512]) -> bool {
    mbr[446..510].chunks_exact(16).any(|e| e[4] == 0xee)
}

/// Call `visit` for matching partition spans only after validating the
/// entire primary table. A true return from the visitor stops iteration.
pub fn visit_type(
    mbr: &[u8; 512],
    sectors: u32,
    type_guid: [u8; 16],
    read: &mut impl FnMut(u32, &mut [u8; 512]) -> bool,
    mut visit: impl FnMut(Span, &mut dyn FnMut(u32, &mut [u8; 512]) -> bool) -> bool,
) -> Result<(), Error> {
    visit_filtered(mbr, sectors, read, |guid| guid == type_guid,
        |_, span, read| visit(span, read))
}

/// Identify selectable data partitions without repeating validation or
/// publishing EFI system partitions as DOS data volumes.
pub(crate) fn visit_basic_slots(
    mbr: &[u8; 512],
    sectors: u32,
    read: &mut impl FnMut(u32, &mut [u8; 512]) -> bool,
    mut visit: impl FnMut(u8, Span, &mut dyn FnMut(u32, &mut [u8; 512]) -> bool) -> bool,
) -> Result<(), Error> {
    visit_filtered(mbr, sectors, read, |guid| guid == BASIC_DATA,
        |slot, span, read| visit(slot, span, read))
}

fn visit_filtered(
    mbr: &[u8; 512],
    sectors: u32,
    read: &mut impl FnMut(u32, &mut [u8; 512]) -> bool,
    mut select: impl FnMut(&[u8]) -> bool,
    mut visit: impl FnMut(u8, Span, &mut dyn FnMut(u32, &mut [u8; 512]) -> bool) -> bool,
) -> Result<(), Error> {
    let mut protective = 0;
    if sectors < 68 || mbr[510..512] != [0x55, 0xaa] {
        return Err(Error::ProtectiveMbr);
    }
    for e in mbr[446..510].chunks_exact(16) {
        if e == [0; 16] { continue; }
        if e[4] != 0xee || e[0] != 0 || u32_at(e, 8) != 1 || u32_at(e, 12) != sectors - 1 {
            return Err(Error::ProtectiveMbr);
        }
        protective += 1;
    }
    if protective != 1 { return Err(Error::ProtectiveMbr); }

    let mut b = [0; 512];
    if !read(1, &mut b) { return Err(Error::Read); }
    let size = u32_at(&b, 12) as usize;
    if &b[..8] != b"EFI PART" || u32_at(&b, 8) != 0x0001_0000
        || !(92..=512).contains(&size) || u32_at(&b, 20) != 0
        || u64_at(&b, 24) != 1 || u64_at(&b, 32) != u64::from(sectors - 1)
        || b[56..72] == [0; 16]
    { return Err(Error::Header); }
    let check = u32_at(&b, 16);
    b[16..20].fill(0);
    if !crc_update(u32::MAX, &b[..size]) != check { return Err(Error::Checksum); }
    let first = u64_at(&b, 40);
    let last = u64_at(&b, 48);
    let table = u64_at(&b, 72);
    let entries_crc = u32_at(&b, 88);
    let blocks = (ENTRIES / 4) as u64;
    if u32_at(&b, 80) != ENTRIES as u32 || u32_at(&b, 84) != 128
        || table < 2 || table.checked_add(blocks).is_none_or(|end| end > first)
        || first > last || last >= u64::from(sectors - 1) - blocks
    { return Err(Error::Layout); }

    let mut spans = [EMPTY; ENTRIES];
    let mut selected = [false; ENTRIES];
    let mut crc = u32::MAX;
    for i in 0..blocks {
        if !read((table + i) as u32, &mut b) { return Err(Error::Read); }
        crc = crc_update(crc, &b);
        for (j, entry) in b.chunks_exact(128).enumerate() {
            if entry[..16] == [0; 16] { continue; }
            let begin = u64_at(entry, 32);
            let end = u64_at(entry, 40);
            let idx = i as usize * 4 + j;
            if entry[16..32] == [0; 16] || begin < first || end > last || begin > end
                || spans[..idx].iter().any(|s| u64::from(s.first) <= end && begin <= u64::from(s.last))
            { return Err(Error::Entry); }
            spans[idx] = Span { first: begin as u32, last: end as u32 };
            selected[idx] = select(&entry[..16]);
        }
    }
    if !crc != entries_crc { return Err(Error::Checksum); }
    for (index, (span, selected)) in spans.iter().copied().zip(selected.iter().copied()).enumerate() {
        if selected && visit(index as u8 + 1, span, read) { break; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put64(b: &mut [u8], off: usize, v: u64) { b[off..off+8].copy_from_slice(&v.to_le_bytes()); }
    fn put32(b: &mut [u8], off: usize, v: u32) { b[off..off+4].copy_from_slice(&v.to_le_bytes()); }
    fn fixture() -> ([[u8;512];34], u32) {
        let mut d = [[0u8;512];34];
        d[0][450] = 0xee; d[0][510..].copy_from_slice(&[0x55,0xaa]);
        put32(&mut d[0],454,1); put32(&mut d[0],458,255);
        let h = &mut d[1];
        h[..8].copy_from_slice(b"EFI PART"); put32(h,8,0x10000); put32(h,12,92);
        put64(h,24,1); put64(h,32,255); put64(h,40,34); put64(h,48,222);
        h[56] = 1; put64(h,72,2); put32(h,80,128); put32(h,84,128);
        d[2][..16].copy_from_slice(&BASIC_DATA); d[2][16] = 1;
        put64(&mut d[2],32,40); put64(&mut d[2],40,99);
        seal(&mut d); (d,256)
    }
    fn seal(d: &mut [[u8;512];34]) {
        let crc = !d[2..].iter().fold(u32::MAX, |c,b| crc_update(c,b));
        put32(&mut d[1],88,crc); put32(&mut d[1],16,0);
        let crc = !crc_update(u32::MAX,&d[1][..92]); put32(&mut d[1],16,crc);
    }
    fn run(d: &[[u8;512];34], n:u32) -> (Result<(),Error>, Option<Span>) {
        let mut found = None;
        let verdict = visit_type(&d[0],n,BASIC_DATA,&mut |l,out|{
            d.get(l as usize).is_some_and(|b| { *out = *b; true })
        },|s,_|{found=Some(s);true});
        (verdict,found)
    }
    #[test]
    fn valid_standard_primary() {
        let (d,n)=fixture();
        assert_eq!(!crc_update(u32::MAX,b"123456789"),0xcbf4_3926);
        assert_eq!(run(&d,n),(Ok(()),Some(Span { first:40,last:99 })));
    }
    #[test]
    fn both_crc_failures_never_publish_partition() {
        let (mut d,n)=fixture(); d[1][16]^=1;
        assert_eq!(run(&d,n),(Err(Error::Checksum),None));
        d[1][16]^=1; d[33][511]^=1;
        assert_eq!(run(&d,n),(Err(Error::Checksum),None));
    }
    #[test]
    fn corrupt_ranges_and_hybrid_refused() {
        let (mut d,n)=fixture(); put64(&mut d[2],40,223); seal(&mut d);
        assert_eq!(run(&d,n),(Err(Error::Entry),None));
        d[0][466]=7;
        assert_eq!(run(&d,n),(Err(Error::ProtectiveMbr),None));
    }
    #[test]
    fn distinct_data_slots_keep_their_sparse_numbering() {
        let (mut d, n) = fixture();
        // Non-data slot two is deliberately between the visible volumes.
        d[2][128] = 3; d[2][144] = 1;
        put64(&mut d[2], 160, 100); put64(&mut d[2], 168, 110);
        d[2][384..400].copy_from_slice(&BASIC_DATA);
        d[2][400] = 2;
        put64(&mut d[2], 416, 120); put64(&mut d[2], 424, 150);
        seal(&mut d);
        let mut slots = [0; 2];
        let mut pos = 0;
        visit_basic_slots(&d[0], n, &mut |l, b| {
            d.get(l as usize).is_some_and(|s| { *b = *s; true })
        }, |i, _, _| { slots[pos] = i; pos += 1; false }).unwrap();
        assert_eq!(slots, [1, 4]);
    }

    #[test]
    fn overlapping_other_types_refused_even_with_valid_crc() {
        let (mut d,n)=fixture();
        d[2][128]=3; d[2][144]=1;
        put64(&mut d[2],160,90); put64(&mut d[2],168,120); seal(&mut d);
        assert_eq!(run(&d,n),(Err(Error::Entry),None));
    }
}
