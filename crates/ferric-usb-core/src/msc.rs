// SPDX-License-Identifier: GPL-2.0-only
//! USB Bulk-Only Transport and SCSI wire-format helpers extracted from OHCI.
//! These only construct/interpret values; they never perform device I/O.

const USB_MSC_CBW_SIG: u32 = 0x4342_5355;
const SCSI_TEST_UNIT_READY: u8 = 0x00;
const SCSI_START_STOP_UNIT: u8 = 0x1B;
const SCSI_READ10: u8 = 0x28;
const SCSI_WRITE10: u8 = 0x2A;
const SCSI_SYNCHRONIZE_CACHE10: u8 = 0x35;
const SCSI_SENSE_NOT_READY: u8 = 0x02;
const SCSI_SENSE_UNIT_ATTENTION: u8 = 0x06;

/// Bulk-Only Transport data-stage direction.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BotDirection {
    None,
    DataIn,
    DataOut,
}

/// Classification of a SCSI `TEST UNIT READY` + `REQUEST SENSE` probe.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TurOutcome {
    Ready,
    MediaChanged,
    MediaRemoved,
    Error,
}

/// Build a 31-byte USB Mass Storage Bulk-Only Transport Command Block Wrapper (CBW).
pub fn build_msc_cbw(
    tag: u32,
    data_len: u32,
    dir: BotDirection,
    cdb: &[u8],
) -> Option<[u8; 31]> {
    if cdb.is_empty() || cdb.len() > 16 {
        return None;
    }
    if dir == BotDirection::None && data_len != 0 {
        return None;
    }
    let mut cbw = [0u8; 31];
    cbw[0..4].copy_from_slice(&USB_MSC_CBW_SIG.to_le_bytes());
    cbw[4..8].copy_from_slice(&tag.to_le_bytes());
    cbw[8..12].copy_from_slice(&data_len.to_le_bytes());
    cbw[12] = match dir {
        BotDirection::DataIn if data_len > 0 => 0x80,
        _ => 0x00,
    };
    cbw[13] = 0; // LUN 0
    cbw[14] = cdb.len() as u8;
    cbw[15..15 + cdb.len()].copy_from_slice(cdb);
    Some(cbw)
}

/// Validate LBA range and 512-byte sector alignment using checked 64-bit arithmetic
/// (Gate 3 large-drive contract).
pub const fn validate_msc_lba_and_len(
    lba: u32,
    sector_count: u16,
    total_sectors: u32,
    sector_size: u32,
    buf_len: usize,
) -> bool {
    if sector_size != 512 || total_sectors == 0 || sector_count == 0 {
        return false;
    }
    let expected_bytes = (sector_count as usize) * 512;
    if buf_len != expected_bytes {
        return false;
    }
    let end_lba = (lba as u64) + (sector_count as u64);
    end_lba <= (total_sectors as u64)
}

/// Pack a 10-byte SCSI `READ(10)` (`0x28`) CDB (386-pure, avoids `BSWAP`).
pub fn build_scsi_read10_cdb(lba: u32, blocks: u16) -> [u8; 10] {
    [
        SCSI_READ10,
        0,
        ((core::hint::black_box(lba) >> 24) & 0xFF) as u8,
        ((lba >> 16) & 0xFF) as u8,
        ((lba >> 8) & 0xFF) as u8,
        (lba & 0xFF) as u8,
        0,
        ((blocks >> 8) & 0xFF) as u8,
        (blocks & 0xFF) as u8,
        0,
    ]
}

/// Pack a 10-byte SCSI `WRITE(10)` (`0x2A`) CDB (386-pure, avoids `BSWAP`).
pub fn build_scsi_write10_cdb(lba: u32, blocks: u16) -> [u8; 10] {
    [
        SCSI_WRITE10,
        0,
        ((core::hint::black_box(lba) >> 24) & 0xFF) as u8,
        ((lba >> 16) & 0xFF) as u8,
        ((lba >> 8) & 0xFF) as u8,
        (lba & 0xFF) as u8,
        0,
        ((blocks >> 8) & 0xFF) as u8,
        (blocks & 0xFF) as u8,
        0,
    ]
}

/// Pack a 10-byte SCSI `SYNCHRONIZE CACHE(10)` (`0x35`) CDB (LBA=0, blocks=0 => flush all).
pub const fn build_scsi_sync_cache10_cdb() -> [u8; 10] {
    [SCSI_SYNCHRONIZE_CACHE10, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

/// Pack a 6-byte SCSI `START STOP UNIT` (`0x1B`) CDB.
/// Safe eject sets `eject=true, start=false` (`LoEj=1, Start=0` => byte 4 = `0x02`).
pub const fn build_scsi_start_stop_unit_cdb(eject: bool, start: bool) -> [u8; 6] {
    let flags = ((eject as u8) << 1) | (start as u8);
    [SCSI_START_STOP_UNIT, 0, 0, 0, flags, 0]
}

/// Pack a 6-byte SCSI `TEST UNIT READY` (`0x00`) CDB.
pub const fn build_scsi_test_unit_ready_cdb() -> [u8; 6] {
    [SCSI_TEST_UNIT_READY, 0, 0, 0, 0, 0]
}

/// Classify a `TEST UNIT READY` result + `REQUEST SENSE` key/ASC into a media-check outcome.
pub const fn classify_tur_sense(tur_ok: bool, sense_key: u8, _asc: u8) -> TurOutcome {
    if tur_ok {
        return TurOutcome::Ready;
    }
    match sense_key & 0x0F {
        SCSI_SENSE_UNIT_ATTENTION => TurOutcome::MediaChanged,
        SCSI_SENSE_NOT_READY => TurOutcome::MediaRemoved,
        _ => TurOutcome::Error,
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_read_and_write_cdbs_without_truncating_lba_or_count() {
        assert_eq!(build_scsi_read10_cdb(0x1234_abcd, 0x0201),
                   [0x28, 0, 0x12, 0x34, 0xab, 0xcd, 0, 2, 1, 0]);
        assert_eq!(build_scsi_write10_cdb(u32::MAX, u16::MAX),
                   [0x2a, 0, 255, 255, 255, 255, 0, 255, 255, 0]);
    }

    #[test]
    fn cbw_preserves_endianness_direction_and_cdb_length() {
        let read = build_scsi_read10_cdb(3, 1);
        let cbw = build_msc_cbw(0x0102_0304, 512, BotDirection::DataIn, &read).unwrap();
        assert_eq!(&cbw[..15], b"USBC\x04\x03\x02\x01\x00\x02\x00\x00\x80\x00\x0a");
        assert_eq!(&cbw[15..25], &read);
        assert_eq!(&cbw[25..], &[0; 6]);
        assert_eq!(build_msc_cbw(0, 512, BotDirection::DataOut, &read).unwrap()[12], 0);
        assert!(build_msc_cbw(0, 1, BotDirection::None, &read).is_none());
        assert!(build_msc_cbw(0, 0, BotDirection::None, &[]).is_none());
        assert!(build_msc_cbw(0, 0, BotDirection::None, &[0; 17]).is_none());
    }

    #[test]
    fn rejects_wrong_sector_geometry_and_crossing_end_of_media() {
        assert!(validate_msc_lba_and_len(u32::MAX - 1, 1, u32::MAX, 512, 512));
        assert!(!validate_msc_lba_and_len(u32::MAX - 1, 2, u32::MAX, 512, 1024));
        assert!(!validate_msc_lba_and_len(0, 1, 1, 4096, 4096));
        assert!(!validate_msc_lba_and_len(0, 0, 1, 512, 0));
        assert!(!validate_msc_lba_and_len(0, 1, 1, 512, 513));
    }

    #[test]
    fn flush_and_eject_keep_the_existing_command_contract() {
        assert_eq!(build_scsi_test_unit_ready_cdb(), [0; 6]);
        assert_eq!(build_scsi_sync_cache10_cdb(), [0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(build_scsi_start_stop_unit_cdb(true, false), [0x1b, 0, 0, 0, 2, 0]);
        assert_eq!(classify_tur_sense(false, 6, 0x28), TurOutcome::MediaChanged);
        assert_eq!(classify_tur_sense(false, 2, 0x3a), TurOutcome::MediaRemoved);
        assert_eq!(classify_tur_sense(true, 2, 0x3a), TurOutcome::Ready);
    }
}
