// SPDX-License-Identifier: GPL-2.0-only
//! Fixed native FAT write admission, no controller or DOS side effects.
use crate::fat_slots::FatSlot;
use abi::partition;

pub const PIN_BYTES: usize = 1048;
pub const MAGIC: &[u8; 8] = b"FATPIN01";
pub const EXFAT_MAGIC: &[u8; 8] = b"EXFPIN01";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pin<'a> {
    slot: u8,
    capacity: u32,
    start: u32,
    count: u32,
    sector0: &'a [u8],
    boot: &'a [u8],
}
impl<'a> Pin<'a> {
    pub fn parse(bytes: &'a [u8; PIN_BYTES]) -> Option<Self> {
        Self::parse_kind(bytes, MAGIC)
    }
    pub fn parse_exfat(bytes: &'a [u8; PIN_BYTES]) -> Option<Self> {
        Self::parse_kind(bytes, EXFAT_MAGIC)
    }
    fn parse_kind(bytes: &'a [u8; PIN_BYTES], magic: &[u8; 8]) -> Option<Self> {
        if &bytes[..8] != magic || !(1..=128).contains(&bytes[8])
            || bytes[9..12] != [0; 3] { return None; }
        let n = |i| u32::from_le_bytes(bytes[i..i+4].try_into().unwrap());
        let (capacity, start, count) = (n(12), n(16), n(20));
        if start == 0 || count == 0 || start.checked_add(count)? > capacity { return None; }
        Some(Self { slot: bytes[8], capacity, start, count,
            sector0: &bytes[24..536], boot: &bytes[536..] })
    }
    pub fn bind(self, capacity: u32, generation: u16,
        read: impl FnMut(u32, &mut [u8; 512]) -> bool) -> Option<Scope> {
        self.bind_checked(capacity, generation, read, crate::fat_slots::has_geometry)
    }
    /// Read independently of the filesystem's cached unit map and validate
    /// the complete MBR/GPT table before the candidate is armed.
    pub fn bind_checked(self, capacity: u32, generation: u16,
        mut read: impl FnMut(u32, &mut [u8; 512]) -> bool,
        geometry: impl Fn(partition::Partition, &[u8; 512]) -> bool) -> Option<Scope> {
        if capacity != self.capacity || generation == 0 { return None; }
        let mut found = None;
        partition::visit(capacity, |lba, out| {
            read(lba, out) && (lba != 0 || out == self.sector0)
        }, |p, r| {
            if p.slot != self.slot { return false; }
            let mut boot = [0; 512];
            if (p.first, p.sectors) == (self.start, self.count) && r(p.first, &mut boot)
                && boot == self.boot && geometry(p, &boot)
            {
                found = Some(Scope { partition: p, capacity, generation });
            }
            true
        }).ok()?;
        found
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope {
    partition: partition::Partition,
    capacity: u32,
    generation: u16,
}
impl Scope {
    pub const fn partition(self) -> partition::Partition { self.partition }
    pub fn contains(self, lba: u32) -> bool {
        lba.checked_sub(self.partition.first).is_some_and(|i| i < self.partition.sectors)
    }
    pub fn same_media(self, capacity: u32, generation: Option<u16>) -> bool {
        capacity == self.capacity && generation == Some(self.generation)
    }
    pub fn permits(self, unit: FatSlot) -> bool {
        let p = unit.partition;
        p.slot == self.partition.slot && p.kind == self.partition.kind
            && p.first == self.partition.first && p.sectors <= self.partition.sectors
    }
    pub fn lba(self, unit: FatSlot, offset: u32, count: u32) -> Option<u32> {
        if !self.permits(unit) { return None; }
        unit.translate(offset, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> [u8; PIN_BYTES] {
        let mut p = [0; PIN_BYTES];
        p[..8].copy_from_slice(MAGIC);
        p[8] = 1;
        for (i, n) in [(12, 500u32), (16, 10), (20, 400)] {
            p[i..i+4].copy_from_slice(&n.to_le_bytes());
        }
        let m = &mut p[24..536];
        m[450] = 1;
        m[454..458].copy_from_slice(&10u32.to_le_bytes());
        m[458..462].copy_from_slice(&400u32.to_le_bytes());
        m[510..].copy_from_slice(&[0x55, 0xaa]);
        let b = &mut p[536..];
        b[0]=0xeb;
        b[11..13].copy_from_slice(&512u16.to_le_bytes());
        b[13]=1;
        b[14]=1;
        b[16]=2;
        b[17]=16;
        b[19..21].copy_from_slice(&350u16.to_le_bytes());
        b[21]=0xf8;
        b[22]=2;
        b[510..].copy_from_slice(&[0x55,0xaa]);
        p
    }
    fn read(p: &[u8; PIN_BYTES], lba: u32, b: &mut [u8; 512]) -> bool {
        match lba { 0 => b.copy_from_slice(&p[24..536]), 10 => b.copy_from_slice(&p[536..]), _ => return false }
        true
    }
    #[test]
    fn disabled_wrong_disk_wrong_vbr_and_wrong_slot_refuse() {
        assert!(Pin::parse(&[0; PIN_BYTES]).is_none());
        assert!(Pin::parse_exfat(&[0; PIN_BYTES]).is_none());
        let mut ex = fixture();
        ex[..8].copy_from_slice(EXFAT_MAGIC);
        assert!(Pin::parse(&ex).is_none());
        assert!(Pin::parse_exfat(&ex).is_some());
        let expected = fixture();
        let pin = Pin::parse(&expected).unwrap();
        for (sector, byte) in [(0, 13), (10, 43)] {
            assert!(pin.bind(500, 9, |lba,b| {
                let good = read(&expected,lba,b);
                if sector == lba { b[byte] ^= 1; }
                good
            }).is_none());
        }
        assert!(pin.bind(501,9,|l,b|read(&expected,l,b)).is_none());
        assert!(pin.bind(500,0,|l,b|read(&expected,l,b)).is_none());
        let mut wrong_slot = expected;
        wrong_slot[8] = 2;
        assert!(Pin::parse(&wrong_slot).unwrap().bind(500,9,|l,b|read(&expected,l,b)).is_none());
    }
    #[test]
    fn pinning_generation_and_whole_range() {
        let expected = fixture();
        let scope = Pin::parse(&expected).unwrap().bind(500,9,|l,b|read(&expected,l,b)).unwrap();
        assert!(scope.same_media(500,Some(9)));
        assert!(!scope.contains(0));
        assert!(!scope.contains(9));
        assert!(scope.contains(10));
        assert!(scope.contains(409));
        assert!(!scope.contains(410));
        assert!(!scope.same_media(500,Some(10)));
        assert!(!scope.same_media(500,None));
        let mut unit = None;
        crate::fat_slots::visit(500, |l,b|read(&expected,l,b), |u| {unit=Some(u); true}).unwrap();
        let unit = unit.unwrap();
        assert_eq!(scope.lba(unit,349,1), Some(359));
        assert_eq!(scope.lba(unit,349,2), None);
        assert_eq!(scope.lba(unit,u32::MAX,2), None);
        assert_eq!(scope.lba(unit,0,0), None);
        let mut other = unit;
        other.partition.slot = 2;
        assert_eq!(scope.lba(other,0,1), None);
    }
}
