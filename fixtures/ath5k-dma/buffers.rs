//! Fixed, test-only one-page memory layout. No DMA or device access.

pub const PAGE_BYTES: usize = 4096;
pub const RX_DESC: usize = 0x040;
pub const TX_DESC: usize = 0x080;
pub const RX_PAYLOAD: usize = 0x100;
pub const TX_PAYLOAD: usize = 0x800;
pub const BUFFER_CAPACITY: usize = 1600;
const DESC_BYTES: usize = 64;
const GUARDS: [(usize, usize); 4] = [
    (0, RX_DESC),
    (TX_DESC + DESC_BYTES, RX_PAYLOAD),
    (RX_PAYLOAD + BUFFER_CAPACITY, TX_PAYLOAD),
    (TX_PAYLOAD + BUFFER_CAPACITY, PAGE_BYTES),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Address,
    Extent,
    Guard,
    Descriptor,
    Read,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub start: u32,
    pub next: u32,
    pub payload: u32,
    pub length: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role { Guard, Descriptor, Payload }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub role: Role,
    pub start: u32,
    pub size: u32,
}

/// Only describes a validated topology; does not attest the page is retained.
/// Base must be the physical result from the platform and the independently
/// pinned value in the order, not a value chosen from the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    physical: u32,
}

impl Layout {
    pub fn new(physical: u32, pinned_physical: u32) -> Result<Self, Error> {
        if physical == 0 || physical != pinned_physical
            || physical % PAGE_BYTES as u32 != 0
            || physical.checked_add(PAGE_BYTES as u32 - 1).is_none()
        {
            return Err(Error::Address);
        }
        Ok(Self { physical })
    }

    pub fn bus_base(self) -> u32 { self.physical }

    /// Complete page coverage in bus-address order for the future report.
    pub fn regions(self) -> [Span; 8] {
        use Role::*;
        [
            (Guard, 0, RX_DESC),
            (Descriptor, RX_DESC, TX_DESC),
            (Descriptor, TX_DESC, TX_DESC + DESC_BYTES),
            (Guard, GUARDS[1].0, GUARDS[1].1),
            (Payload, RX_PAYLOAD, RX_PAYLOAD + BUFFER_CAPACITY),
            (Guard, GUARDS[2].0, GUARDS[2].1),
            (Payload, TX_PAYLOAD, TX_PAYLOAD + BUFFER_CAPACITY),
            (Guard, GUARDS[3].0, GUARDS[3].1),
        ].map(|(role, start, end)| Span { role, start: self.physical + start as u32, size: (end-start) as u32 })
    }

    fn descriptor(self, offset: usize, payload: usize, length: usize) -> Descriptor {
        Descriptor {
            start: self.physical + offset as u32,
            next: 0,
            payload: self.physical + payload as u32,
            length: length as u32,
        }
    }

    /// Check all descriptor slot bytes against the transaction’s pinned words,
    /// including reserved/status/padding bytes. Word 3 contains the buffer
    /// length (low 12 bits) on both AR5212 RX and four-word TX descriptors.
    /// Return only a map derived from the contents of the validated bytes.
    pub fn verify(
        self, mut read: impl FnMut(usize) -> Option<u8>,
        expected_tx: [u32; 8], tx_len: usize,
    ) -> Result<[Descriptor; 2], Error> {
        if tx_len == 0 || tx_len > BUFFER_CAPACITY {
            return Err(Error::Extent);
        }
        let rx = self.descriptor(RX_DESC, RX_PAYLOAD, BUFFER_CAPACITY);
        let tx = self.descriptor(TX_DESC, TX_PAYLOAD, tx_len);
        let expected_rx = [0, rx.payload, 0, rx.length, 0, 0, 0, 0];
        if expected_tx[0] != tx.next || expected_tx[1] != tx.payload
            || expected_tx[3] & 0x0fff != tx.length
            || expected_tx[6] != 0 || expected_tx[7] != 0
        {
            return Err(Error::Descriptor);
        }
        verify_guards(&mut read)?;
        let mut result = [rx, tx];
        for (i, (offset, expected)) in [(RX_DESC, expected_rx), (TX_DESC, expected_tx)]
            .into_iter().enumerate()
        {
            let mut words = [0; 8];
            for j in 0..DESC_BYTES {
                let byte = read(offset + j).ok_or(Error::Read)?;
                if j < 32 {
                    words[j / 4] |= u32::from(byte) << ((j % 4) * 8);
                } else if byte != 0 {
                    return Err(Error::Descriptor);
                }
            }
            if words != expected {
                return Err(Error::Descriptor);
            }
            result[i].next = words[0];
            result[i].payload = words[1];
            result[i].length = words[3] & 0x0fff;
        }
        Ok(result)
    }
}

pub fn guard_byte(offset: usize) -> u8 {
    0xa5 ^ (offset as u8).rotate_left(3) ^ ((offset >> 8) as u8)
}

/// Use after a stop to check guards without treating changing descriptor
/// status words as a preparation verdict. No result here proves drain.
pub fn verify_guards(mut read: impl FnMut(usize) -> Option<u8>) -> Result<(), Error> {
    for (begin, end) in GUARDS {
        for offset in begin..end {
            if read(offset).ok_or(Error::Read)? != guard_byte(offset) {
                return Err(Error::Guard);
            }
        }
    }
    Ok(())
}

/// Initialize only the guard bytes. The resident must separately initialize the
/// known descriptor/payload slots while the engines are disabled.
pub fn fill_guards(mut write: impl FnMut(usize, u8)) {
    for (begin, end) in GUARDS {
        for offset in begin..end {
            write(offset, guard_byte(offset));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: u32 = 0x104000;
    const LEN: usize = 100;

    fn test_page() -> ([u8; PAGE_BYTES], [u32; 8], Layout) {
        let layout = Layout::new(BASE, BASE).unwrap();
        let mut page = [0; PAGE_BYTES];
        fill_guards(|i, v| page[i] = v);
        let rx = [0, BASE + RX_PAYLOAD as u32, 0, BUFFER_CAPACITY as u32, 0, 0, 0, 0];
        let tx = [0, BASE + TX_PAYLOAD as u32, 104, LEN as u32, 0, 0, 0, 0];
        for (start, words) in [(RX_DESC, rx), (TX_DESC, tx)] {
            for (i, word) in words.into_iter().enumerate() {
                page[start + i * 4..start + i * 4 + 4].copy_from_slice(&word.to_le_bytes());
            }
        }
        (page, tx, layout)
    }

    #[test]
    fn stable_slots_and_pinned_physical_range() {
        let (page, tx, layout) = test_page();
        let out = layout.verify(|i| page.get(i).copied(), tx, LEN).unwrap();
        assert_eq!(out[0], Descriptor { start: BASE + RX_DESC as u32, next: 0,
                                       payload: BASE + RX_PAYLOAD as u32, length: 1600 });
        assert_eq!(out[1].length, LEN as u32);
        for base in [0, BASE + 4096, BASE + 1] {
            assert_eq!(Layout::new(base, BASE), Err(Error::Address));
        }
    }

    #[test]
    fn regions_cover_every_byte_between_the_guards() {
        let layout = Layout::new(0xffff_f000, 0xffff_f000).unwrap();
        let mut cursor = u64::from(layout.bus_base());
        for span in layout.regions() {
            assert_eq!(u64::from(span.start), cursor);
            assert_ne!(span.size, 0);
            cursor += u64::from(span.size);
        }
        assert_eq!(cursor, 1u64 << 32);
        assert_eq!(layout.regions()[0].role, Role::Guard);
        assert_eq!(layout.regions()[7].role, Role::Guard);
    }

    #[test]
    fn refuses_changed_links_targets_lengths_status_and_padding() {
        let (original, tx, layout) = test_page();
        for offset in [RX_DESC, RX_DESC + 4, RX_DESC + 12, RX_DESC + 16, TX_DESC + 4,
                       TX_DESC + 12, TX_DESC + 28, TX_DESC + 63] {
            let mut page = original;
            page[offset] ^= 1;
            assert_eq!(layout.verify(|i| page.get(i).copied(), tx, LEN), Err(Error::Descriptor));
        }
    }

    #[test]
    fn refuses_illegal_expected_tx_and_bounded_length() {
        let (page, tx, layout) = test_page();
        for (word, value) in [(0, BASE), (1, BASE + RX_PAYLOAD as u32), (3, 0), (7, 1)] {
            let mut changed = tx;
            changed[word] = value;
            assert_eq!(layout.verify(|i| page.get(i).copied(), changed, LEN), Err(Error::Descriptor));
        }
        for len in [0, BUFFER_CAPACITY + 1, usize::MAX] {
            assert_eq!(layout.verify(|i| page.get(i).copied(), tx, len), Err(Error::Extent));
        }
    }

    #[test]
    fn guards_checked_end_to_end_and_short_read_refused() {
        let (original, tx, layout) = test_page();
        for offset in [0, TX_DESC + DESC_BYTES, RX_PAYLOAD + BUFFER_CAPACITY, PAGE_BYTES - 1] {
            let mut page = original;
            page[offset] ^= 1;
            assert_eq!(layout.verify(|i| page.get(i).copied(), tx, LEN), Err(Error::Guard));
        }
        assert_eq!(layout.verify(|i| (i != TX_DESC).then_some(original[i]), tx, LEN), Err(Error::Read));
    }
}
