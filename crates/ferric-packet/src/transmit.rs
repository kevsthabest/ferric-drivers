//! Hardware-independent Crynwr Ethernet transmit admission.
//! DOS address checks and actual device I/O belong to the caller.

use crate::PacketStats;

pub const MIN_ETHERNET_BYTES: usize = 14;
pub const MAX_ETHERNET_BYTES: usize = 1514;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    InvalidBuffer,
    Failed,
    Accepted,
}

/// Check the buffer first, as the standalone ATH5K ABI does. An invalid
/// address returns CANT_SEND but does not increment the outbound error count.
/// A valid address with an invalid length or a rejected submission does.
/// Accepted means the provider took the frame, not that it reached the wire.
pub fn submit<T>(
    stats: &mut PacketStats,
    length: usize,
    validate: impl FnOnce(usize) -> Option<T>,
    send: impl FnOnce(T, usize) -> bool,
) -> Outcome {
    let Some(buffer) = validate(length) else {
        return Outcome::InvalidBuffer;
    };
    if !(MIN_ETHERNET_BYTES..=MAX_ETHERNET_BYTES).contains(&length) || !send(buffer, length) {
        stats.record_tx_error();
        return Outcome::Failed;
    }
    stats.record_tx(length as u32);
    Outcome::Accepted
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn preserves_check_order_and_legacy_counters() {
        for length in [0, 1, 13, 14, 60, 1514, 1515, 65535] {
            for valid_address in [false, true] {
                for accepted_by_device in [false, true] {
                    let mut stats = PacketStats::new();
                    let stage = Cell::new(0);
                    let outcome = submit(
                        &mut stats,
                        length,
                        |n| {
                            assert_eq!(stage.replace(1), 0);
                            assert_eq!(n, length);
                            valid_address.then_some(0x1234)
                        },
                        |buffer, n| {
                            assert_eq!(stage.replace(2), 1);
                            assert_eq!((buffer, n), (0x1234, length));
                            accepted_by_device
                        },
                    );
                    let (expected, stats_words, stage_expected) = match (
                        valid_address,
                        (14..=1514).contains(&length),
                        accepted_by_device,
                    ) {
                        (false, _, _) => (Outcome::InvalidBuffer, [0; 7], 1),
                        (true, false, _) => (Outcome::Failed, [0, 0, 0, 0, 0, 1, 0], 1),
                        (true, true, false) => (Outcome::Failed, [0, 0, 0, 0, 0, 1, 0], 2),
                        (true, true, true) => {
                            (Outcome::Accepted, [0, 1, 0, length as u32, 0, 0, 0], 2)
                        }
                    };
                    assert_eq!(outcome, expected);
                    assert_eq!(*stats.words(), stats_words);
                    assert_eq!(stage.get(), stage_expected);
                }
            }
        }
    }
}
