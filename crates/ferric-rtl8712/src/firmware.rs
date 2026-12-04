//! Bounds validation for the RTL8712 firmware container. Format reference:
//! Linux v6.12 drivers/staging/rtl8712/{rtl8712_hal.h,hal_init.c}.
//! This parser validates structure, not firmware authenticity.

const FIXED_HEADER: usize = 32;
const PRIVATE_LEN: usize = 48;
pub const MAX_IMAGE: usize = 200_000;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Size,
    Signature,
    PrivateLength,
    SectionLength,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Image<'a> {
    pub version: u16,
    pub private: &'a [u8],
    pub imem: &'a [u8],
    pub sram: &'a [u8],
    /// Trailing DMEM bytes, if supplied. This parser does not stage them.
    pub dmem: &'a [u8],
}

pub fn parse(bytes: &[u8]) -> Result<Image<'_>, Error> {
    if !(FIXED_HEADER + PRIVATE_LEN..=MAX_IMAGE).contains(&bytes.len()) {
        return Err(Error::Size);
    }
    let word = |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let length = |i| {
        usize::try_from(u32::from_le_bytes([
            bytes[i],
            bytes[i + 1],
            bytes[i + 2],
            bytes[i + 3],
        ]))
        .map_err(|_| Error::SectionLength)
    };
    if !matches!(word(0), 0x8712 | 0x8192) {
        return Err(Error::Signature);
    }
    if length(16)? != PRIVATE_LEN {
        return Err(Error::PrivateLength);
    }
    let (imem, sram, dmem) = (length(8)?, length(12)?, length(4)?);
    if imem == 0 || sram == 0 {
        return Err(Error::SectionLength);
    }
    let start = FIXED_HEADER + PRIVATE_LEN;
    let end_imem = start.checked_add(imem).ok_or(Error::SectionLength)?;
    let end_sram = end_imem.checked_add(sram).ok_or(Error::SectionLength)?;
    if end_sram.checked_add(dmem) != Some(bytes.len()) {
        return Err(Error::SectionLength);
    }
    Ok(Image {
        version: word(2),
        private: &bytes[FIXED_HEADER..start],
        imem: &bytes[start..end_imem],
        sram: &bytes[end_imem..end_sram],
        dmem: &bytes[end_sram..],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [u8; 86] {
        let mut b = [0; 86];
        b[..2].copy_from_slice(&0x8712_u16.to_le_bytes());
        b[2..4].copy_from_slice(&7_u16.to_le_bytes());
        b[4] = 1;
        b[8] = 2;
        b[12] = 3;
        b[16] = 48;
        b[80..].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        b
    }

    #[test]
    fn complete_container() {
        let b = fixture();
        let image = parse(&b).unwrap();
        assert_eq!(image.version, 7);
        assert_eq!(image.private.len(), 48);
        assert_eq!(image.imem, &[1, 2]);
        assert_eq!(image.sram, &[3, 4, 5]);
        assert_eq!(image.dmem, &[6]);
    }

    #[test]
    fn rejects_every_truncation() {
        let b = fixture();
        for end in 0..b.len() {
            assert!(parse(&b[..end]).is_err(), "accepted length {end}");
        }
    }

    #[test]
    fn rejects_other_containers_and_impossible_lengths() {
        let mut b = fixture();
        b[0] = 0;
        assert_eq!(parse(&b), Err(Error::Signature));
        let mut b = fixture();
        b[16] = 0;
        assert_eq!(parse(&b), Err(Error::PrivateLength));
        let mut b = fixture();
        b[8..12].fill(255);
        assert_eq!(parse(&b), Err(Error::SectionLength));
        let mut b = fixture();
        b[12] = 0;
        assert_eq!(parse(&b), Err(Error::SectionLength));
    }
}

/// Maximum payload of one IMEM/SRAM loader record in the Linux reference.
/// It is a device record limit, not a controller transfer allowance.
pub const RECORD_PAYLOAD: usize = 48 * 1024;
pub const RECORD_HEADER: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Imem,
    Sram,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Record<'a> {
    pub payload: &'a [u8],
    header: [u8; RECORD_HEADER],
}

impl Record<'_> {
    pub fn wire_len(&self) -> usize {
        self.header.len() + self.payload.len()
    }

    pub fn encode(&self, buffer: &mut [u8]) -> Result<usize, Error> {
        let len = self.wire_len();
        let out = buffer.get_mut(..len).ok_or(Error::Size)?;
        let (header, payload) = out.split_at_mut(RECORD_HEADER);
        header.copy_from_slice(&self.header);
        payload.copy_from_slice(self.payload);
        Ok(len)
    }
}

impl<'a> Image<'a> {
    /// Format one region at a time. The caller, not this iterator, must
    /// check the device completion status between regions. The firmware
    /// private parameter upload is a separate phase and is not generated
    /// by this method. Trailing DMEM bytes in the file are not sent as code.
    pub fn records(&self, region: Region) -> impl Iterator<Item = Record<'a>> {
        let section = match region {
            Region::Imem => self.imem,
            Region::Sram => self.sram,
        };
        let packets = section.chunks(RECORD_PAYLOAD);
        let count = packets.len();
        packets.enumerate().map(move |(index, payload)| {
            let mut header = [0; RECORD_HEADER];
            let mut flags = payload.len() as u32;
            if index + 1 == count {
                flags |= 1 << 28;
            }
            header[..4].copy_from_slice(&flags.to_le_bytes());
            Record { payload, header }
        })
    }
}

#[cfg(test)]
mod record_tests {
    use super::*;

    #[test]
    fn multiple_records_keep_boundaries_and_final_flag() {
        let imem = [0xa5; RECORD_PAYLOAD + 1];
        let image = Image {
            version: 0,
            private: &[0; 48],
            imem: &imem,
            sram: &[7; 2],
            dmem: &[9; 48],
        };
        let mut records = image.records(Region::Imem);
        let mut buffer = [0xff; RECORD_HEADER + RECORD_PAYLOAD + 1];
        let first = records.next().unwrap();
        let len = first.encode(&mut buffer).unwrap();
        assert_eq!(len, RECORD_HEADER + RECORD_PAYLOAD);
        assert_eq!(buffer[..4], (RECORD_PAYLOAD as u32).to_le_bytes());
        assert!(buffer[4..RECORD_HEADER].iter().all(|&i| i == 0));
        assert_eq!(buffer[len], 0xff);
        let last = records.next().unwrap();
        assert_eq!(last.encode(&mut buffer).unwrap(), 33);
        assert_eq!(buffer[..4], ((1_u32 << 28) | 1).to_le_bytes());
        assert_eq!(buffer[32], 0xa5);
        assert_eq!(records.next(), None);
        let sram = image.records(Region::Sram).next().unwrap();
        let mut too_short = [0xff; 33];
        assert_eq!(sram.encode(&mut too_short), Err(Error::Size));
        assert_eq!(too_short, [0xff; 33]);
        assert_eq!(sram.encode(&mut buffer).unwrap(), 34);
        assert_eq!(&buffer[32..34], &[7, 7]);
        assert_eq!(buffer[..4], ((1_u32 << 28) | 2).to_le_bytes());
    }
}
