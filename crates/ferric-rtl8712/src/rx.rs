//! Decode RTL8712 USB data records, not the enclosed 802.11 frames.
//! Reference: Linux v6.12 rtl8712_recv.c and usb_ops_linux.c.

const DESC: usize = 24;
const ALIGNMENT: usize = 128;
pub const MAX_USB_RX_BYTES: usize = 9_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    TransferSize,
    FirmwareEvent,
    EmptyAggregate,
    Truncated,
    EmptyRecord,
    UnexpectedEvent,
    TrailingBytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record<'a> {
    /// Opaque metadata, not part of the 802.11 payload.
    pub driver_info: &'a [u8],
    /// Raw record data; not an Ethernet frame or a trusted decrypted payload.
    pub payload: &'a [u8],
    pub crc_error: bool,
    /// Descriptor hint only; a clear flag does not authenticate a frame.
    pub software_decrypt: bool,
}

#[derive(Debug)]
pub struct Aggregate<'a> {
    rest: &'a [u8],
    remaining: u8,
}

/// Device-level dispatch. The firmware area is only length-bounded here;
/// the C2H consumer still must validate every inner event.
#[derive(Debug)]
pub enum Transfer<'a> {
    Data(Aggregate<'a>),
    FirmwareEvents(&'a [u8]),
}

impl<'a> Transfer<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        check_transfer_size(bytes)?;
        if !is_event(bytes) {
            return Aggregate::parse(bytes).map(Self::Data);
        }
        let start = payload_start(word(bytes, 0));
        let area = bytes.get(start..).ok_or(Error::Truncated)?;
        // The upstream event routine advances using the inner headers,
        // not the outer low-14-bit data length. Do not guess a pad length.
        if area.len() < 8 {
            return Err(Error::Truncated);
        }
        Ok(Self::FirmwareEvents(area))
    }
}

fn check_transfer_size(bytes: &[u8]) -> Result<(), Error> {
    if !(DESC..=MAX_USB_RX_BYTES).contains(&bytes.len()) {
        return Err(Error::TransferSize);
    }
    Ok(())
}

fn payload_start(descriptor: u32) -> usize {
    DESC + 8 * ((descriptor >> 16) & 0xf) as usize
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn is_event(bytes: &[u8]) -> bool {
    word(bytes, 4) & 0x1ff == 0x1ff
}

fn split_record(bytes: &[u8], final_record: bool) -> Result<(Record<'_>, &[u8]), Error> {
    if bytes.len() < DESC {
        return Err(Error::Truncated);
    }
    if is_event(bytes) {
        return Err(Error::UnexpectedEvent);
    }
    let descriptor = word(bytes, 0);
    let payload_len = (descriptor & 0x3fff) as usize;
    if payload_len == 0 {
        return Err(Error::EmptyRecord);
    }
    let payload_at = payload_start(descriptor);
    let end = payload_at + payload_len;
    let aligned = end.next_multiple_of(ALIGNMENT);
    if end > bytes.len() {
        return Err(Error::Truncated);
    }
    let next = if final_record {
        // Be deliberately narrow before capture: no surplus data beyond one
        // full final padding span, and no ambiguous partial padding.
        if bytes.len() != end && bytes.len() != aligned {
            return Err(Error::TrailingBytes);
        }
        bytes.len()
    } else {
        if aligned > bytes.len() {
            return Err(Error::Truncated);
        }
        aligned
    };
    Ok((
        Record {
            driver_info: &bytes[DESC..payload_at],
            payload: &bytes[payload_at..end],
            crc_error: descriptor & (1 << 14) != 0,
            software_decrypt: descriptor & (1 << 27) != 0,
        },
        &bytes[next..],
    ))
}

impl<'a> Aggregate<'a> {
    /// Check the *entire* declared transfer before exposing any frame.
    /// A whole-transfer firmware event is explicitly routed elsewhere.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        check_transfer_size(bytes)?;
        if is_event(bytes) {
            return Err(Error::FirmwareEvent);
        }
        let remaining = (word(bytes, 8) >> 16) as u8;
        if remaining == 0 {
            return Err(Error::EmptyAggregate);
        }
        let mut tail = bytes;
        for n in (1..=remaining).rev() {
            (_, tail) = split_record(tail, n == 1)?;
        }
        Ok(Self {
            rest: bytes,
            remaining,
        })
    }
}

impl<'a> Iterator for Aggregate<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        // parse() established all offsets, and the bytes are immutable.
        let (record, tail) = split_record(self.rest, self.remaining == 1).ok()?;
        self.rest = tail;
        self.remaining -= 1;
        Some(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(buf: &mut [u8], payload_len: u32, info_units: u32, count: u8, flags: u32) {
        buf[..4].copy_from_slice(&(payload_len | (info_units << 16) | flags).to_le_bytes());
        buf[8..12].copy_from_slice(&(u32::from(count) << 16).to_le_bytes());
    }

    #[test]
    fn separates_driver_info_payload_and_aggregate_padding() {
        let mut wire = [0; 256];
        put(&mut wire, 76, 1, 2, 1 << 23); // QoS flag is not a USB offset.
        wire[24..32].fill(0x91);
        wire[32..108].fill(0x42);
        wire[108..128].fill(0xfe);
        put(&mut wire[128..], 60, 0, 0, (1 << 14) | (1 << 27));
        wire[152..212].fill(0x73);
        for end in [212, 256] {
            let mut rx = Aggregate::parse(&wire[..end]).unwrap();
            assert_eq!(
                rx.next(),
                Some(Record {
                    driver_info: &[0x91; 8],
                    payload: &[0x42; 76],
                    crc_error: false,
                    software_decrypt: false
                })
            );
            assert_eq!(
                rx.next(),
                Some(Record {
                    driver_info: &[],
                    payload: &[0x73; 60],
                    crc_error: true,
                    software_decrypt: true
                })
            );
            assert_eq!(rx.next(), None);
        }
    }

    #[test]
    fn refuses_truncated_or_inconsistent_aggregate_before_delivery() {
        let mut wire = [0; 257];
        put(&mut wire, 60, 0, 2, 0);
        put(&mut wire[128..], 60, 0, 0, 0);
        for n in 0..212 {
            assert!(Aggregate::parse(&wire[..n]).is_err(), "prefix length {n}");
        }
        for n in [213, 255, 257] {
            assert_eq!(
                Aggregate::parse(&wire[..n]).unwrap_err(),
                Error::TrailingBytes
            );
        }
        put(&mut wire, 60, 0, 1, 0);
        assert_eq!(
            Aggregate::parse(&wire[..256]).unwrap_err(),
            Error::TrailingBytes
        );
        put(&mut wire, 60, 0, 255, 0);
        assert_eq!(
            Aggregate::parse(&wire[..256]).unwrap_err(),
            Error::Truncated
        );
    }

    #[test]
    fn never_treats_firmware_events_as_data() {
        let mut wire = [0; 256];
        put(&mut wire, 60, 0, 2, 0);
        wire[4..8].copy_from_slice(&0x1234_01ffu32.to_le_bytes());
        assert_eq!(Aggregate::parse(&wire).unwrap_err(), Error::FirmwareEvent);
        wire[4..8].fill(0);
        put(&mut wire[128..], 60, 0, 0, 0);
        wire[132..136].copy_from_slice(&0x1ffu32.to_le_bytes());
        assert_eq!(Aggregate::parse(&wire).unwrap_err(), Error::UnexpectedEvent);
    }

    #[test]
    fn bounds_count_length_and_driver_info_without_wrapping() {
        let mut wire = [0; 128];
        put(&mut wire, 1, 0, 0, 0);
        assert_eq!(Aggregate::parse(&wire).unwrap_err(), Error::EmptyAggregate);
        put(&mut wire, 0, 15, 1, 0);
        assert_eq!(Aggregate::parse(&wire).unwrap_err(), Error::EmptyRecord);
        put(&mut wire, 1, 15, 1, 0);
        assert_eq!(Aggregate::parse(&wire).unwrap_err(), Error::Truncated);
        put(&mut wire, 0x3fff, 15, 1, 0);
        assert_eq!(Aggregate::parse(&wire).unwrap_err(), Error::Truncated);
        assert_eq!(
            Aggregate::parse(&[0; MAX_USB_RX_BYTES + 1]).unwrap_err(),
            Error::TransferSize
        );
    }
}
