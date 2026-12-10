// SPDX-License-Identifier: GPL-2.0-only
//! Candidate boot-lifetime DOS FAT unit map, separate from the USB runtime.
//! This layer has no ability to install a drive, write a sector, or rebind
//! an existing DOS letter to different media.
use crate::fat_slots::{self, FatSlot};
use abi::partition;

pub const MAX_UNITS: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    NotReady,
    NoVolume,
    TooManyVolumes,
    Scan(partition::Error),
}

pub struct FatUnits {
    units: [Option<FatSlot>; MAX_UNITS],
    count: usize,
    generation: u16,
    retired: bool,
}

impl FatUnits {
    /// Build the complete map locally. Nothing should be published to DOS
    /// if any VBR read errors, no supported volumes exist, the count exceeds
    /// the supported units, or the medium changes during this scan.
    pub fn discover(
        capacity: u32,
        mut generation: impl FnMut() -> Option<u16>,
        read: impl FnMut(u32, &mut [u8; 512]) -> bool,
    ) -> Result<Self, Error> {
        let initial = generation().filter(|&g| g != 0).ok_or(Error::NotReady)?;
        let mut map = Self { units: [None; MAX_UNITS], count: 0, generation: initial, retired: false };
        let mut too_many = false;
        fat_slots::visit(capacity, read, |f| {
            if map.count == MAX_UNITS {
                too_many = true;
                return true;
            }
            map.units[map.count] = Some(f);
            map.count += 1;
            false
        }).map_err(Error::Scan)?;
        if generation() != Some(initial) { return Err(Error::NotReady); }
        if too_many { return Err(Error::TooManyVolumes); }
        if map.count == 0 { return Err(Error::NoVolume); }
        Ok(map)
    }

    pub fn count(&self) -> u8 { self.count as u8 }

    pub fn index_for_slot(&self, slot: u8) -> Option<u8> {
        self.units.iter().position(|u| u.is_some_and(|f| f.partition.slot == slot))
            .map(|i| i as u8)
    }

    /// A stale/unavailable medium retires this map for the rest of the
    /// boot. A subsequent repeated generation cannot revive it.
    pub fn unit(&mut self, index: u8, current_generation: Option<u16>) -> Option<FatSlot> {
        if self.retired || current_generation != Some(self.generation) {
            self.retired = true;
            return None;
        }
        self.units.get(usize::from(index)).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn vbr(num_secs: u16) -> [u8; 512] {
        let mut b = [0; 512];
        b[0] = 0xeb;
        b[11..13].copy_from_slice(&512u16.to_le_bytes());
        b[13] = 1;
        b[14..16].copy_from_slice(&1u16.to_le_bytes());
        b[16] = 2;
        b[17..19].copy_from_slice(&16u16.to_le_bytes());
        b[19..21].copy_from_slice(&num_secs.to_le_bytes());
        b[21] = 0xf8;
        b[22..24].copy_from_slice(&2u16.to_le_bytes());
        b[510..].copy_from_slice(&[0x55, 0xaa]);
        b
    }

    fn mbr() -> [u8; 512] {
        let mut m = [0; 512];
        m[510..].copy_from_slice(&[0x55, 0xaa]);
        for (slot, start) in [(0, 10u32), (3, 500)] {
            let o = 446 + slot * 16;
            m[o + 4] = 1;
            m[o + 8..o + 12].copy_from_slice(&start.to_le_bytes());
            m[o + 12..o + 16].copy_from_slice(&400u32.to_le_bytes());
        }
        m
    }

    fn read(lba: u32, b: &mut [u8; 512]) -> bool {
        *b = match lba {
            0 => mbr(),
            10 => vbr(350),
            500 => vbr(360),
            _ => return false,
        }; true
    }

    #[test]
    fn dos_dense_units_keep_separate_sparse_partition_bounds() {
        let mut map = FatUnits::discover(900, || Some(1), read).unwrap();
        assert_eq!(map.count(), 2);
        let first = map.unit(0, Some(1)).unwrap();
        let second = map.unit(1, Some(1)).unwrap();
        assert_eq!((first.partition.slot, second.partition.slot), (1, 4));
        assert_eq!(first.translate(349, 1), Some(359));
        assert_eq!(second.translate(349, 1), Some(849));
        assert_eq!(first.translate(349, 2), None);
        assert!(map.unit(2, Some(1)).is_none());
        assert!(map.unit(0, Some(1)).is_some());
    }

    #[test]
    fn removal_retires_all_letters_even_if_generation_repeats() {
        let mut map = FatUnits::discover(900, || Some(1), read).unwrap();
        assert!(map.unit(0, None).is_none());
        assert!(map.unit(1, Some(1)).is_none());
    }

    #[test]
    fn later_io_failure_or_generation_change_publishes_no_units() {
        assert!(matches!(FatUnits::discover(900, || Some(1), |lba, b| {
            lba != 500 && read(lba, b)
        }), Err(Error::Scan(partition::Error::Read))));
        let generation = Cell::new(1);
        assert!(matches!(FatUnits::discover(900, || Some(generation.get()), |lba, b| {
            if lba == 500 { generation.set(2); }
            read(lba, b)
        }), Err(Error::NotReady)));
    }
}
