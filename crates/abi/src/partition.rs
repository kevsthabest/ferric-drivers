// SPDX-License-Identifier: GPL-2.0-only
//! Complete-table, read-only partition discovery for 512-byte DOS storage.
//! Slot numbers are physical table indices, not compacted drive letters.

use crate::gpt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Mbr(u8),
    GptBasic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Partition {
    pub slot: u8,
    pub kind: Kind,
    pub first: u32,
    pub sectors: u32,
}

impl Partition {
    /// Translate a nonempty, entirely contained range. No partial range is
    /// published; the caller must refuse the whole DOS request if it fails.
    pub fn translate(self, sector: u32, count: u32) -> Option<u32> {
        if count == 0 || sector.checked_add(count)? > self.sectors {
            return None;
        }
        let absolute = self.first.checked_add(sector)?;
        absolute.checked_add(count - 1)?;
        Some(absolute)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Read,
    Mbr,
    Gpt(gpt::Error),
}

fn le32(s: &[u8]) -> u32 { u32::from_le_bytes(s.try_into().unwrap()) }

/// Visit supported *data* slots after the full table validates. MBR
/// extended containers, EFI and unknown types still count toward overlap
/// checks but are not published. Logical partitions in EBRs are not followed.
pub fn visit(
    capacity: u32,
    mut read: impl FnMut(u32, &mut [u8; 512]) -> bool,
    mut each: impl FnMut(Partition, &mut dyn FnMut(u32, &mut [u8; 512]) -> bool) -> bool,
) -> Result<(), Error> {
    let mut boot = [0; 512];
    if capacity == 0 || !read(0, &mut boot) { return Err(Error::Read); }
    if gpt::has_protective_entry(&boot) {
        return gpt::visit_basic_slots(&boot, capacity, &mut read, |slot, s, r| {
            each(Partition { slot, kind: Kind::GptBasic, first: s.first,
                            sectors: s.last - s.first + 1 }, r)
        }).map_err(Error::Gpt);
    }
    if boot[510..512] != [0x55, 0xaa] { return Err(Error::Mbr); }
    let mut all: [Option<Partition>; 4] = [None; 4];
    for (i, row) in boot[446..510].chunks_exact(16).enumerate() {
        if row.iter().all(|&b| b == 0) { continue; }
        let ty = row[4];
        let first = le32(&row[8..12]);
        let sectors = le32(&row[12..16]);
        let end = first.checked_add(sectors).ok_or(Error::Mbr)?;
        if !matches!(row[0], 0 | 0x80) || ty == 0 || first == 0 || sectors == 0
            || end > capacity
            || all[..i].iter().flatten().any(|p| first < p.first + p.sectors && p.first < end)
        {
            return Err(Error::Mbr);
        }
        all[i] = Some(Partition { slot: i as u8 + 1, kind: Kind::Mbr(ty), first, sectors });
    }
    for p in all.into_iter().flatten() {
        if matches!(p.kind, Kind::Mbr(0x01 | 0x04 | 0x06 | 0x07 | 0x0b | 0x0c | 0x0e))
            && each(p, &mut read)
        {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(mbr: &mut [u8; 512], slot: usize, kind: u8, start: u32, count: u32) {
        let o = 446 + slot * 16;
        mbr[o + 4] = kind;
        mbr[o + 8..o + 12].copy_from_slice(&start.to_le_bytes());
        mbr[o + 12..o + 16].copy_from_slice(&count.to_le_bytes());
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
    }

    #[test]
    fn preserves_indices_and_skips_efi() {
        let mut mbr = [0; 512];
        put(&mut mbr, 0, 7, 100, 50);
        put(&mut mbr, 1, 0xef, 150, 20);
        put(&mut mbr, 3, 6, 190, 10);
        let mut slots = [0; 3];
        let mut i = 0;
        let r = visit(200, |s, b| { assert_eq!(s, 0); *b = mbr; true }, |p, _| {
            slots[i] = p.slot; i += 1; false
        });
        assert_eq!(r, Ok(()));
        assert_eq!(slots, [1, 4, 0]);
    }

    #[test]
    fn rejects_late_bad_row_before_visiting_any() {
        for (start, count) in [(140, 10), (180, 30), (u32::MAX, 2)] {
            let mut mbr = [0; 512];
            put(&mut mbr, 0, 7, 100, 50);
            put(&mut mbr, 3, 0xef, start, count);
            assert_eq!(visit(200, |_, b| { *b = mbr; true },
                |_, _| panic!("partial table escaped validation")), Err(Error::Mbr));
        }
    }

    #[test]
    fn translated_requests_cannot_cross_into_neighbor() {
        let p = Partition { slot: 1, kind: Kind::Mbr(6), first: 100, sectors: 50 };
        assert_eq!(p.translate(49, 1), Some(149));
        assert_eq!(p.translate(49, 2), None);
        assert_eq!(p.translate(0, 0), None);
        assert_eq!(p.translate(u32::MAX, 2), None);
    }
}
