// SPDX-License-Identifier: GPL-2.0-only
//! Strict FAT volume geometry for a future multi-unit DOS block driver.
//! The current mounted FAT fixture and integrated driver remain unchanged.
use abi::partition::{self, Kind, Partition};
use crate::fat_ro::{parse_bpb, FatKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FatSlot {
    pub partition: Partition,
    pub kind: FatKind,
    bpb: [u8; 53],
}

impl FatSlot {
    /// FAT12/16 uses the legacy 25 bytes; FAT32 needs the extended BPB.
    pub fn dos_bpb(&self) -> &[u8] {
        &self.bpb[..if self.kind == FatKind::Fat32 { 53 } else { 25 }]
    }

    /// For a whole DOS request before issuing any sector transfer.
    pub fn translate(self, relative: u32, count: u32) -> Option<u32> {
        self.partition.translate(relative, count)
    }
}

fn read16(v: &[u8], pos: usize) -> u16 {
    u16::from_le_bytes([v[pos], v[pos + 1]])
}

fn read32(v: &[u8], pos: usize) -> u32 {
    u32::from_le_bytes(v[pos..pos + 4].try_into().unwrap())
}

/// Check the VBR against the already validated partition and shorten the
/// exported extent to the actual filesystem, excluding any trailing slack.
fn decode(p: Partition, vbr: &[u8; 512]) -> Option<FatSlot> {
    if !matches!(vbr[0], 0xe9 | 0xeb)
        || matches!(&vbr[3..11], b"NTFS    " | b"EXFAT   ")
    { return None; }
    let vol = parse_bpb(vbr, p.first)?;
    if vol.sec_per_clus > 128 || vbr[21] < 0xf0 || (vbr[21] != 0xf0 && vbr[21] < 0xf8) {
        return None;
    }
    let small = u32::from(read16(vbr, 19));
    let large = read32(vbr, 32);
    let total = if small == 0 { large } else if large == 0 { small } else { return None; };
    if total > p.sectors { return None; }
    let entries = vol.total_clusters.checked_add(2)?;
    let fat_bytes = vol.fat_secs.checked_mul(512)?;
    let fat16 = read16(vbr, 22);
    let roots = read16(vbr, 17);
    let needed = match vol.kind {
        FatKind::Fat12 if fat16 != 0 && roots != 0 => {
            entries.checked_mul(3)?.checked_add(1)? / 2
        }
        FatKind::Fat16 if fat16 != 0 && roots != 0 => entries.checked_mul(2)?,
        FatKind::Fat32 if small == 0 && fat16 == 0 && roots == 0
            && entries <= 0x0fff_fff0
            && (2..entries).contains(&vol.root_cluster) => entries.checked_mul(4)?,
        _ => return None,
    };
    if needed > fat_bytes { return None; }
    let mut bpb = [0; 53];
    bpb.copy_from_slice(&vbr[11..64]);
    // The driver applies the partition offset itself.
    bpb[17..21].fill(0);
    Some(FatSlot { partition: Partition { sectors: total, ..p }, kind: vol.kind, bpb })
}

pub fn has_geometry(p: Partition, boot: &[u8; 512]) -> bool {
    decode(p, boot).is_some()
}

/// Yield mountable data partitions in stable table order, not EFI partitions.
/// A non-FAT slot is skipped; loss of a required boot-sector read is an error.
/// A caller building a cached unit table must publish it only on Ok.
pub fn visit(
    capacity: u32,
    read: impl FnMut(u32, &mut [u8; 512]) -> bool,
    mut each: impl FnMut(FatSlot) -> bool,
) -> Result<(), partition::Error> {
    let mut read_error = false;
    partition::visit(capacity, read, |p, read| {
        if matches!(p.kind, Kind::Mbr(0x07)) { return false; }
        let mut vbr = [0; 512];
        if !read(p.first, &mut vbr) {
            read_error = true;
            return true;
        }
        decode(p, &vbr).is_some_and(&mut each)
    })?;
    if read_error { Err(partition::Error::Read) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vbr(kind: FatKind) -> [u8; 512] {
        let (fat, total, roots) = match kind {
            FatKind::Fat12 => (2u16, 400u32, 32u16),
            FatKind::Fat16 => (24, 6000, 32),
            FatKind::Fat32 => (600, 70000, 0),
        };
        let mut b = [0; 512];
        b[0] = 0xeb;
        b[11..13].copy_from_slice(&512u16.to_le_bytes());
        b[13] = 1;
        b[14..16].copy_from_slice(&32u16.to_le_bytes());
        b[16] = 2;
        b[17..19].copy_from_slice(&roots.to_le_bytes());
        b[21] = 0xf8;
        b[28..32].copy_from_slice(&100u32.to_le_bytes());
        b[32..36].copy_from_slice(&total.to_le_bytes());
        if kind == FatKind::Fat32 {
            b[36..40].copy_from_slice(&u32::from(fat).to_le_bytes());
            b[44..48].copy_from_slice(&2u32.to_le_bytes());
        } else {
            b[22..24].copy_from_slice(&fat.to_le_bytes());
        }
        b[510..].copy_from_slice(&[0x55, 0xaa]);
        b
    }

    #[test]
    fn geometry_exposes_no_sectors_from_partition_slack() {
        for kind in [FatKind::Fat12, FatKind::Fat16, FatKind::Fat32] {
            let vbr = vbr(kind);
            let total = read32(&vbr, 32);
            let p = Partition { slot: 1, kind: Kind::GptBasic, first: 100, sectors: total + 10 };
            let f = decode(p, &vbr).unwrap();
            assert_eq!(f.kind, kind);
            assert_eq!(f.dos_bpb().len(), if kind == FatKind::Fat32 { 53 } else { 25 });
            assert_eq!(&f.dos_bpb()[17..21], &[0; 4]);
            assert_eq!(f.translate(total - 1, 1), Some(100 + total - 1));
            assert_eq!(f.translate(total - 1, 2), None);
            assert!(decode(Partition { sectors: total - 1, ..p }, &vbr).is_none());
        }
    }

    #[test]
    fn two_fat_slots_remain_distinct_and_efi_never_appears() {
        let mut mbr = [0; 512];
        mbr[510..].copy_from_slice(&[0x55, 0xaa]);
        for (i, ty, start, count) in [(0, 1, 100u32, 500u32), (1, 0xef, 600, 50), (3, 6, 700, 6000)] {
            let o = 446 + i * 16;
            mbr[o + 4] = ty;
            mbr[o + 8..o + 12].copy_from_slice(&start.to_le_bytes());
            mbr[o + 12..o + 16].copy_from_slice(&count.to_le_bytes());
        }
        let mut got = Vec::new();
        visit(8000, |lba, buf| {
            *buf = match lba {
                0 => mbr,
                100 => vbr(FatKind::Fat12),
                700 => vbr(FatKind::Fat16),
                _ => panic!("unexpected read {lba}"),
            }; true
        }, |f| { got.push((f.partition.slot, f.kind)); false }).unwrap();
        assert_eq!(got, [(1, FatKind::Fat12), (4, FatKind::Fat16)]);
    }
}
