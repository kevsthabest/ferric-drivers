//! Seven Crynwr packet-driver counters, in their DOS ABI order.

const WORD_COUNT: usize = 7;

pub struct PacketStats([u32; WORD_COUNT]);

impl PacketStats {
    pub const WORD_COUNT: usize = WORD_COUNT;
    pub const BYTE_COUNT: usize = Self::WORD_COUNT * size_of::<u32>();

    pub const fn new() -> Self {
        Self([0; Self::WORD_COUNT])
    }

    /// Callers serialize these words little-endian for DOS.
    pub const fn words(&self) -> &[u32; Self::WORD_COUNT] {
        &self.0
    }

    pub fn record_rx(&mut self, bytes: u32) {
        self.0[0] = self.0[0].wrapping_add(1);
        self.0[2] = self.0[2].wrapping_add(bytes);
    }

    pub fn record_tx(&mut self, bytes: u32) {
        self.0[1] = self.0[1].wrapping_add(1);
        self.0[3] = self.0[3].wrapping_add(bytes);
    }

    pub fn record_tx_error(&mut self) {
        self.0[5] = self.0[5].wrapping_add(1);
    }

    pub fn record_rx_drop(&mut self) {
        self.0[6] = self.0[6].wrapping_add(1);
    }
}

impl Default for PacketStats {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_word_order_and_reserved_rx_error_slot() {
        let mut s = PacketStats::new();
        s.record_rx(60);
        s.record_rx(72);
        s.record_tx(1514);
        s.record_tx_error();
        s.record_rx_drop();
        s.record_rx_drop();
        s.record_rx_drop();
        assert_eq!(*s.words(), [2, 1, 132, 1514, 0, 1, 3]);
        assert_eq!(PacketStats::BYTE_COUNT, 28);
    }

    #[test]
    fn counters_wrap_independently() {
        let mut s = PacketStats([u32::MAX; 7]);
        s.record_rx(60);
        s.record_tx(1514);
        s.record_tx_error();
        s.record_rx_drop();
        assert_eq!(*s.words(), [0, 0, 59, 1513, u32::MAX, 0, 0]);
    }
}
