//! Offline encoding for the narrow, non-aggregated RTL8712 station TX path.
//! No endpoint discovery, transmission, key handling or radio ownership.

use crate::usb::{Endpoint, Profile, Speed};
use wifi_core::frame::{TYPE_DATA, parse_header};

const DESCRIPTOR_BYTES: usize = 32;
const MIN_MPDU: usize = 24 + 8; // legacy MAC header + SNAP
const MAX_MPDU: usize = MIN_MPDU + 1500;
const OWN: u32 = 1 << 31;
const FIRST: u32 = 1 << 27;
const LAST: u32 = 1 << 26;
const NON_QOS: u32 = 1 << 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    Firmware,
    Basic1Mbps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Endpoint,
    ProfileMismatch,
    MacId,
    FrameLength,
    UnsupportedFrame,
    PacketBoundary,
    BufferTooShort,
}

/// Candidate non-aggregated best-effort route for a matched reference layout.
/// Constructing this value never opens an endpoint or authorizes binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BestEffortOut {
    endpoint: Endpoint,
}

impl BestEffortOut {
    pub fn from_matched_profile(observed: &Profile, expected: &Profile) -> Result<Self, Error> {
        observed
            .match_capture(expected)
            .map_err(|_| Error::ProfileMismatch)?;
        Self::from_profile(observed)
    }

    /// For callers, such as a live Session, that already checked the pin.
    pub(crate) fn from_profile(observed: &Profile) -> Result<Self, Error> {
        let endpoints = observed.config.endpoints();
        // Start with the Linux reference 4- and 6-pipe maps. Do not infer a
        // FIFO assignment from endpoint count or direction alone.
        let expected_addresses: &[u8] = match endpoints.len() {
            4 => &[0x83, 0x04, 0x06, 0x0d],
            6 => &[0x83, 0x04, 0x05, 0x06, 0x07, 0x0d],
            _ => return Err(Error::Endpoint),
        };
        if !expected_addresses
            .iter()
            .all(|addr| endpoints.iter().any(|ep| ep.address == *addr))
        {
            return Err(Error::Endpoint);
        }
        let endpoint = endpoints
            .iter()
            .copied()
            .find(|e| e.address == 0x06)
            .ok_or(Error::Endpoint)?;
        validate_endpoint(observed.config.speed, endpoint)?;
        Ok(Self { endpoint })
    }

    pub fn endpoint(self) -> Endpoint {
        self.endpoint
    }
}

fn validate_endpoint(speed: Speed, endpoint: Endpoint) -> Result<(), Error> {
    let max_packet = match speed {
        Speed::Full => 64,
        Speed::High => 512,
    };
    if endpoint.address == 0x06 && endpoint.max_packet == max_packet {
        Ok(())
    } else {
        Err(Error::Endpoint)
    }
}

pub(crate) fn record_len(mpdu_len: usize) -> Result<usize, Error> {
    if !(MIN_MPDU..=MAX_MPDU).contains(&mpdu_len) {
        return Err(Error::FrameLength);
    }
    Ok(DESCRIPTOR_BYTES + mpdu_len)
}

/// Wrap one already-formed, FCS-free legacy To-DS data frame. The caller
/// supplies the firmware MAC ID and a matched-profile best-effort
/// bulk OUT endpoint. This does not verify station association or physical endpoint
/// mapping, and must not be installed as a generic raw-frame transmitter.
/// Errors leave output untouched.
pub fn encode(
    out: &mut [u8],
    mpdu: &[u8],
    route: BestEffortOut,
    mac_id: u8,
    rate: Rate,
) -> Result<usize, Error> {
    if mac_id > 31 {
        return Err(Error::MacId);
    }
    let used = record_len(mpdu.len())?;
    let (header, header_len) = parse_header(mpdu).ok_or(Error::UnsupportedFrame)?;
    // Keep to the ordinary To-DS header used by wifi-core. Unknown protocol
    // versions and additional control flags require separate qualification.
    if header.frame_type != TYPE_DATA
        || header.subtype != 0
        || !header.to_ds
        || header.from_ds
        || header.protected
        || mpdu[0] & 3 != 0
        || mpdu[1] != 1
        || header.seq & 0xf != 0
        || !individual(header.addr1)
        || !individual(header.addr2)
        || mpdu[header_len..header_len + 6] != [0xaa, 0xaa, 3, 0, 0, 0]
    {
        return Err(Error::UnsupportedFrame);
    }
    // The reference selects a special offset and eight extra bytes at this
    // length. Wait for a transfer capture rather than guessing their placement.
    if used.is_multiple_of(usize::from(route.endpoint.max_packet)) {
        return Err(Error::PacketBoundary);
    }
    let record = out.get_mut(..used).ok_or(Error::BufferTooShort)?;
    let mut words = [0u32; 8];
    words[0] = OWN | FIRST | LAST | ((DESCRIPTOR_BYTES as u32) << 16) | mpdu.len() as u32;
    // Queue selection and priority are both zero for this best-effort profile.
    words[1] = NON_QOS | u32::from(mac_id);
    if rate == Rate::Basic1Mbps {
        words[4] = 0x8000_0000;
        words[5] = 0x001f_8000;
    }
    for (field, word) in record[..DESCRIPTOR_BYTES].chunks_exact_mut(4).zip(words) {
        field.copy_from_slice(&word.to_le_bytes());
    }
    record[DESCRIPTOR_BYTES..].copy_from_slice(mpdu);
    Ok(used)
}

fn individual(addr: [u8; 6]) -> bool {
    addr[0] & 1 == 0 && addr != [0; 6]
}

#[cfg(test)]
mod tests {
    use super::*;
    use wifi_core::frame::encap_eth_to_80211;

    const HI: Endpoint = Endpoint {
        address: 6,
        max_packet: 512,
    };
    const FULL: Endpoint = Endpoint {
        address: 6,
        max_packet: 64,
    };

    fn station(out: &mut [u8], size: usize) -> &[u8] {
        let mut eth = [0x5a; 1514];
        eth[..6].fill(0xff); // LAN broadcast still uses a unicast RF receiver.
        eth[12..14].copy_from_slice(&0x0806u16.to_be_bytes());
        let n = encap_eth_to_80211(out, &eth[..size - 18], &[2; 6], &[4; 6], 29, None);
        assert_eq!(n, size);
        &out[..n]
    }

    fn profile(addresses: &[u8]) -> Profile {
        use crate::usb::{Configuration, Device, tests::DEVICE};
        let size = 18 + 7 * addresses.len();
        let mut raw = [0; 60];
        raw[..18].copy_from_slice(&[
            9,
            2,
            size as u8,
            0,
            1,
            1,
            0,
            128,
            50,
            9,
            4,
            0,
            0,
            addresses.len() as u8,
            0xff,
            0xff,
            0xff,
            0,
        ]);
        for (d, &address) in raw[18..size].chunks_exact_mut(7).zip(addresses) {
            d.copy_from_slice(&[7, 5, address, 2, 0, 2, 0]);
        }
        Profile {
            device: Device::parse(&DEVICE).unwrap(),
            config: Configuration::parse(&raw[..size], Speed::High).unwrap(),
        }
    }

    #[test]
    fn routes_only_known_endpoint_sets_on_exact_match() {
        for p in [
            profile(&[0x83, 4, 6, 0xd]),
            profile(&[4, 5, 6, 7, 0xd, 0x83]),
        ] {
            assert_eq!(
                BestEffortOut::from_matched_profile(&p, &p)
                    .unwrap()
                    .endpoint(),
                HI
            );
            let mut drift = p;
            drift.device.release_bcd += 1;
            assert_eq!(
                BestEffortOut::from_matched_profile(&drift, &p),
                Err(Error::ProfileMismatch)
            );
        }
        for p in [
            profile(&[0x83, 4, 6, 0xc]),
            profile(&[0x83, 0x86, 4, 0xd]),
            profile(&[0x83, 6]),
        ] {
            assert_eq!(
                BestEffortOut::from_matched_profile(&p, &p),
                Err(Error::Endpoint)
            );
        }
    }

    #[test]
    fn exact_wire_words_and_shared_frame_bytes() {
        let mut frame = [0; MAX_MPDU];
        let mpdu = station(&mut frame, 78);
        let mut out = [0xa5; 112];
        let n = encode(
            &mut out,
            mpdu,
            BestEffortOut { endpoint: HI },
            7,
            Rate::Basic1Mbps,
        )
        .unwrap();
        assert_eq!(n, 110);
        assert_eq!(
            &out[..32],
            &[
                0x4e, 0, 0x20, 0x8c, 7, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0, 0x80,
                0x1f, 0, 0, 0, 0, 0, 0, 0, 0, 0
            ]
        );
        assert_eq!(&out[32..n], mpdu);
        assert_eq!(&out[n..], &[0xa5; 2]);
        encode(
            &mut out,
            mpdu,
            BestEffortOut { endpoint: HI },
            0,
            Rate::Firmware,
        )
        .unwrap();
        assert_eq!(&out[16..24], &[0; 8]);
    }

    #[test]
    fn endpoint_boundary_lengths_are_not_guessed() {
        let mut frame = [0; MAX_MPDU];
        let mut out = [0; DESCRIPTOR_BYTES + MAX_MPDU];
        for (ep, cases) in [
            (FULL, [95, 96, 97]),
            (HI, [479, 480, 481]),
            (HI, [991, 992, 993]),
        ] {
            for (i, n) in cases.into_iter().enumerate() {
                let result = encode(
                    &mut out,
                    station(&mut frame, n),
                    BestEffortOut { endpoint: ep },
                    31,
                    Rate::Firmware,
                );
                assert_eq!(
                    result,
                    if i == 1 {
                        Err(Error::PacketBoundary)
                    } else {
                        Ok(32 + n)
                    }
                );
            }
        }
    }

    #[test]
    fn refuses_unqualified_frames_or_endpoint_without_writing() {
        let mut frame = [0; 64];
        station(&mut frame, 64);
        let mut out = [0xa5; 96];
        for (i, mask) in [
            (0, 1),
            (0, 0x80),
            (1, 0x40),
            (1, 4),
            (1, 2),
            (4, 1),
            (22, 1),
            (24, 1),
        ] {
            frame[i] ^= mask;
            assert_eq!(
                encode(
                    &mut out,
                    &frame,
                    BestEffortOut { endpoint: HI },
                    1,
                    Rate::Firmware
                ),
                Err(Error::UnsupportedFrame)
            );
            frame[i] ^= mask;
        }
        for ep in [
            Endpoint { address: 0, ..HI },
            Endpoint {
                address: 0x83,
                ..HI
            },
            Endpoint {
                address: 0x13,
                ..HI
            },
            FULL,
        ] {
            assert_eq!(validate_endpoint(Speed::High, ep), Err(Error::Endpoint));
        }
        assert_eq!(
            encode(
                &mut out,
                &frame,
                BestEffortOut { endpoint: HI },
                32,
                Rate::Firmware
            ),
            Err(Error::MacId)
        );
        assert_eq!(
            encode(
                &mut out[..95],
                &frame,
                BestEffortOut { endpoint: HI },
                1,
                Rate::Firmware
            ),
            Err(Error::BufferTooShort)
        );
        assert_eq!(
            encode(
                &mut out,
                &frame[..31],
                BestEffortOut { endpoint: HI },
                1,
                Rate::Firmware
            ),
            Err(Error::FrameLength)
        );
        assert_eq!(out, [0xa5; 96]);
    }
}
