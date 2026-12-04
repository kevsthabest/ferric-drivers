//! Hardware-independent packet-driver policy from standalone ATH5K.
//! Drivers still own the DOS interrupt, address validation, callbacks, frame
//! buffers, and DMA or USB policy. The shared core never dereferences a pointer.
#![no_std]
#![forbid(unsafe_code)]

pub mod dos_buffer;
pub mod receive;
pub mod service;
mod stats;
pub mod transmit;

pub use stats::PacketStats;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Conflict,
    TableFull,
    UnknownHandle,
    ReceiverBusy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Registration {
    filter: Option<u16>,
    receiver: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub handle: usize,
    /// Opaque DOS callback address, already validated by the caller.
    pub receiver: u32,
}

pub struct Receivers<const N: usize> {
    table: [Option<Registration>; N],
}

impl<const N: usize> Receivers<N> {
    pub const fn new() -> Self {
        Self { table: [None; N] }
    }

    pub fn busy(&self) -> bool {
        self.table.iter().any(Option::is_some)
    }

    pub fn receiver(&self, handle: usize) -> Option<u32> {
        self.table.get(handle.checked_sub(1)?)?.map(|r| r.receiver)
    }

    /// A wildcard conflicts with all registrations; an exact EtherType
    /// conflicts with itself or a wildcard. Preserve ATH5K error priority.
    pub fn register(&mut self, filter: Option<u16>, receiver: u32) -> Result<usize, Error> {
        if self
            .table
            .iter()
            .flatten()
            .any(|r| r.filter == filter || r.filter.is_none() || filter.is_none())
        {
            return Err(Error::Conflict);
        }
        let index = self
            .table
            .iter()
            .position(Option::is_none)
            .ok_or(Error::TableFull)?;
        self.table[index] = Some(Registration { filter, receiver });
        Ok(index + 1)
    }

    pub fn release(&mut self, handle: usize, in_flight: Option<usize>) -> Result<(), Error> {
        if self.receiver(handle).is_none() {
            return Err(Error::UnknownHandle);
        }
        if in_flight == Some(handle) {
            return Err(Error::ReceiverBusy);
        }
        self.table[handle - 1] = None;
        Ok(())
    }

    /// Legacy standalone ATH5K receive policy: mode 1 disabled, mode 2
    /// individual only, mode 3 individual plus broadcast. Do not claim
    /// multicast support or invent a VLAN filter rule.
    pub fn route(&self, mode: u16, frame: &[u8]) -> Option<Delivery> {
        if !(14..=1514).contains(&frame.len()) {
            return None;
        }
        let group = frame[0] & 1 != 0;
        if mode == 1 || (mode == 2 && group) || (group && frame[..6] != [255; 6]) {
            return None;
        }
        if !matches!(mode, 2 | 3) {
            return None;
        }
        let ethertype = u16::from_be_bytes([frame[12], frame[13]]);
        self.table.iter().enumerate().find_map(|(i, r)| {
            let r = r.as_ref()?;
            (r.filter.is_none() || r.filter == Some(ethertype)).then_some(Delivery {
                handle: i + 1,
                receiver: r.receiver,
            })
        })
    }
}

impl<const N: usize> Default for Receivers<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(dest: [u8; 6], ty: u16) -> [u8; 14] {
        let mut b = [0; 14];
        b[..6].copy_from_slice(&dest);
        b[12..14].copy_from_slice(&ty.to_be_bytes());
        b
    }

    #[test]
    fn conflict_has_priority_and_wildcard_conflicts_both_ways() {
        let mut t = Receivers::<1>::new();
        assert_eq!(t.register(Some(0x0800), 9), Ok(1));
        assert_eq!(t.register(Some(0x0800), 10), Err(Error::Conflict));
        assert_eq!(t.register(Some(0x0806), 10), Err(Error::TableFull));
        assert_eq!(t.register(None, 10), Err(Error::Conflict));
        assert_eq!(t.release(1, None), Ok(()));
        assert_eq!(t.register(None, 10), Ok(1));
        assert_eq!(t.register(Some(0x0800), 10), Err(Error::Conflict));
    }

    #[test]
    fn held_callback_blocks_only_its_own_release() {
        let mut t = Receivers::<4>::new();
        assert!(!t.busy());
        assert_eq!(t.register(Some(0x0800), 9), Ok(1));
        assert_eq!(t.register(Some(0x0806), 10), Ok(2));
        assert!(t.busy());
        assert_eq!(t.receiver(1), Some(9));
        for handle in [0, 5, usize::MAX] {
            assert_eq!(t.release(handle, Some(handle)), Err(Error::UnknownHandle));
        }
        assert_eq!(t.release(1, Some(1)), Err(Error::ReceiverBusy));
        assert_eq!(t.release(2, Some(1)), Ok(()));
        assert_eq!(t.release(1, None), Ok(()));
        assert!(!t.busy());
        assert_eq!(t.register(None, 11), Ok(1));
    }

    #[test]
    fn receive_modes_and_wire_ethertype_match_legacy_policy() {
        let mut t = Receivers::<4>::new();
        t.register(Some(0x0806), 11).unwrap();
        t.register(Some(0x0800), 22).unwrap();
        assert_eq!(
            t.route(2, &frame([2; 6], 0x0800)),
            Some(Delivery {
                handle: 2,
                receiver: 22
            })
        );
        assert_eq!(t.route(2, &frame([255; 6], 0x0800)), None);
        assert_eq!(
            t.route(3, &frame([255; 6], 0x0806)),
            Some(Delivery {
                handle: 1,
                receiver: 11
            })
        );
        assert_eq!(t.route(3, &frame([1; 6], 0x0806)), None);
        assert_eq!(t.route(1, &frame([2; 6], 0x0806)), None);
        assert_eq!(t.route(3, &frame([2; 6], 0x0608)), None);
        assert_eq!(t.route(3, &[0; 13]), None);
        assert_eq!(t.route(3, &[0; 1515]), None);
    }
}
