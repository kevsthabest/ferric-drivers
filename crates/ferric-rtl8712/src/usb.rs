//! Parse a narrowly scoped, vendor-specific USB configuration. Parsing and
//! matching a trusted bench profile are separate decisions; discovery alone
//! does not authorize touching the device.

pub const DWA130_E1: (u16, u16) = (0x07d1, 0x3300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Full,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Device,
    WrongId,
    Config,
    Descriptor,
    Interface,
    Endpoint,
    ProfileMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    pub release_bcd: u16,
}

impl Device {
    pub fn parse(b: &[u8]) -> Result<Self, Error> {
        if b.len() != 18 || b[0..2] != [18, 1] || b[17] != 1 {
            return Err(Error::Device);
        }
        if (
            u16::from_le_bytes([b[8], b[9]]),
            u16::from_le_bytes([b[10], b[11]]),
        ) != DWA130_E1
        {
            return Err(Error::WrongId);
        }
        Ok(Self {
            release_bcd: u16::from_le_bytes([b[12], b[13]]),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub address: u8,
    pub max_packet: u16,
}

impl Endpoint {
    pub fn is_in(self) -> bool {
        self.address & 0x80 != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Configuration {
    pub speed: Speed,
    pub value: u8,
    pub interface: u8,
    pub subclass: u8,
    pub protocol: u8,
    endpoints: [Endpoint; 30],
    count: u8,
}

impl Configuration {
    pub fn parse(b: &[u8], speed: Speed) -> Result<Self, Error> {
        if b.len() < 18
            || b[..2] != [9, 2]
            || usize::from(u16::from_le_bytes([b[2], b[3]])) != b.len()
            || b[4] != 1
            || b[5] == 0
        {
            return Err(Error::Config);
        }
        let i = &b[9..18];
        if i[..2] != [9, 4] || i[3] != 0 || i[5] != 0xff || !(2..=30).contains(&i[4]) {
            return Err(Error::Interface);
        }
        let mut output = Self {
            speed,
            value: b[5],
            interface: i[2],
            subclass: i[6],
            protocol: i[7],
            endpoints: [Endpoint {
                address: 0,
                max_packet: 0,
            }; 30],
            count: 0,
        };
        let mut rest = &b[18..];
        while !rest.is_empty() {
            let n = usize::from(rest[0]);
            if n < 2 || n > rest.len() {
                return Err(Error::Descriptor);
            }
            let (d, tail) = rest.split_at(n);
            rest = tail;
            // Intentionally refuse layouts beyond the single-altsetting,
            // bulk-only MVP until captured descriptors justify support.
            if d[1] != 5 || n != 7 || output.count >= i[4] {
                return Err(Error::Descriptor);
            }
            let address = d[2];
            let max_packet = u16::from_le_bytes([d[4], d[5]]);
            let packet_ok = match speed {
                Speed::Full => matches!(max_packet, 8 | 16 | 32 | 64),
                Speed::High => max_packet == 512,
            };
            if address & 0x70 != 0
                || address & 0x0f == 0
                || d[3] != 2
                || !packet_ok
                || output.endpoints().iter().any(|ep| ep.address == address)
            {
                return Err(Error::Endpoint);
            }
            output.endpoints[usize::from(output.count)] = Endpoint {
                address,
                max_packet,
            };
            output.count += 1;
        }
        if output.count != i[4]
            || !output.endpoints().iter().any(|ep| ep.is_in())
            || !output.endpoints().iter().any(|ep| !ep.is_in())
        {
            return Err(Error::Endpoint);
        }
        Ok(output)
    }

    pub fn endpoints(&self) -> &[Endpoint] {
        &self.endpoints[..usize::from(self.count)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub device: Device,
    pub config: Configuration,
}

impl Profile {
    pub fn match_capture(&self, expected: &Self) -> Result<(), Error> {
        if self == expected {
            Ok(())
        } else {
            Err(Error::ProfileMismatch)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const DEVICE: [u8; 18] =
        [18, 1, 0, 2, 0, 0, 0, 64, 0xd1, 7, 0, 0x33, 0, 2, 0, 0, 0, 1];
    pub(crate) const CONFIG: [u8; 32] = [
        9, 2, 32, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 2, 0xff, 0xff, 0xff, 0, 7, 5, 0x83, 2, 0, 2, 0,
        7, 5, 4, 2, 0, 2, 0,
    ];

    pub(crate) fn profile() -> Profile {
        Profile {
            device: Device::parse(&DEVICE).unwrap(),
            config: Configuration::parse(&CONFIG, Speed::High).unwrap(),
        }
    }

    #[test]
    fn exact_identity_and_profile_only() {
        let mut d = DEVICE;
        d[10] = 2;
        assert_eq!(Device::parse(&d), Err(Error::WrongId));
        let mut different = profile();
        different.device.release_bcd += 1;
        assert_eq!(
            different.match_capture(&profile()),
            Err(Error::ProfileMismatch)
        );
        assert_eq!(profile().match_capture(&profile()), Ok(()));
    }

    #[test]
    fn checks_truncation_duplicate_and_speed() {
        for end in 0..CONFIG.len() {
            assert!(Configuration::parse(&CONFIG[..end], Speed::High).is_err());
        }
        let mut duplicate = CONFIG;
        duplicate[27] = duplicate[20];
        assert_eq!(
            Configuration::parse(&duplicate, Speed::High),
            Err(Error::Endpoint)
        );
        assert_eq!(
            Configuration::parse(&CONFIG, Speed::Full),
            Err(Error::Endpoint)
        );
    }

    #[test]
    fn checks_direction_type_and_interface() {
        for (index, value) in [(20, 3), (21, 3), (12, 1), (14, 8), (25, 0)] {
            let mut b = CONFIG;
            b[index] = value;
            assert!(
                Configuration::parse(&b, Speed::High).is_err(),
                "index {index}"
            );
        }
    }
}
