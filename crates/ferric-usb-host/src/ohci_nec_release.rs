// SPDX-License-Identifier: GPL-2.0-only
//! Fixed NEC OHCI release protocol. No DOS/MMIO backend and no activation path.
const PRIMARY: Binding = Binding {
    bdf: (0, 0x0c, 0),
    id: 0x0035_1033,
    class_rev: 0x0c03_1041,
    bar: 0xf7eb_f000,
    command: 6,
    exclusive_aperture: true,
};
const REV: u16 = 0;
const CONTROL: u16 = 4;
const COMMAND_STATUS: u16 = 8;
const INTERRUPT_ENABLE: u16 = 0x10;
const LEGACY_CONTROL: u16 = 0x100;
const IR: u32 = 1 << 8;
const LEGACY: u32 = 1 << 8;
const OCR: u32 = 1 << 3;
const OC_AND_MIE: u32 = (1 << 30) | (1 << 31);
const BUDGET_MS: u64 = 1000;
const POLL_MS: u64 = 45;
const MAX_POLLS: usize = 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub bdf: (u8, u8, u8),
    pub id: u32,
    pub class_rev: u32,
    pub bar: u32,
    pub command: u16,
    // Must cover competing residents and sibling BAR aliases, not just PCI ID.
    pub exclusive_aperture: bool,
}

/// Interface for a reviewed backend. Time must be monotonic even with CPU IRQs
/// masked. Calls must be bounded; a software deadline cannot interrupt a hung
/// bus transaction, wait implementation, or SMI.
pub trait Io {
    fn binding(&mut self) -> Option<Binding>;
    fn read32(&mut self, offset: u16) -> Option<u32>;
    fn write32(&mut self, offset: u16, value: u32) -> bool;
    fn monotonic_ms(&mut self) -> Option<u64>;
    fn wait_until_ms(&mut self, earliest: u64, deadline: u64) -> bool;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    UnreadableOrChanged,
    NoFirmwareRouting,
    LegacyEnabled,
    NotificationMasked,
    Timing,
    WriteUncertain,
    OwnershipReasserted,
    NoStableAcknowledgment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    NoRequest(Refusal),
    StopAfterRequest(Refusal),
    AcknowledgedOnly,
    AlreadyAttempted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Sample {
    revision: u32,
    routed: bool,
    legacy: bool,
}

fn read(io: &mut impl Io, offset: u16) -> Option<u32> {
    io.read32(offset).filter(|&v| v != u32::MAX)
}

fn sample(io: &mut impl Io) -> Option<Sample> {
    if io.binding()? != PRIMARY {
        return None;
    }
    let revision = read(io, REV)?;
    if revision & !LEGACY != 0x10 {
        return None;
    }
    let routed = read(io, CONTROL)? & IR != 0;
    let legacy = revision & LEGACY != 0 && read(io, LEGACY_CONTROL)? & 1 != 0;
    (io.binding()? == PRIMARY).then_some(Sample {
        revision,
        routed,
        legacy,
    })
}

/// A backend must retain this latch for the entire isolated boot. Creating a
/// fresh latch is not a recovery procedure. Neither result permits USB start.
#[derive(Default)]
pub struct Attempt {
    consumed: bool,
}

impl Attempt {
    pub const fn new() -> Self {
        Self { consumed: false }
    }

    pub fn run(&mut self, io: &mut impl Io) -> Outcome {
        use Outcome::{NoRequest, StopAfterRequest};
        use Refusal::*;
        if self.consumed {
            return Outcome::AlreadyAttempted;
        }
        let Some(start) = io.monotonic_ms() else {
            return NoRequest(Timing);
        };
        let Some(deadline) = start.checked_add(BUDGET_MS) else {
            return NoRequest(Timing);
        };
        let Some(first) = sample(io) else {
            return NoRequest(UnreadableOrChanged);
        };
        if !first.routed {
            return NoRequest(NoFirmwareRouting);
        }
        if first.legacy {
            return NoRequest(LegacyEnabled);
        }
        let Some(next) = start.checked_add(POLL_MS) else {
            return NoRequest(Timing);
        };
        if !io.wait_until_ms(next, deadline) {
            return NoRequest(Timing);
        }
        let Some(ready) = io.monotonic_ms().filter(|&t| t >= next && t < deadline) else {
            return NoRequest(Timing);
        };
        if sample(io) != Some(first) {
            return NoRequest(UnreadableOrChanged);
        }
        let Some(enable) = read(io, INTERRUPT_ENABLE) else {
            return NoRequest(UnreadableOrChanged);
        };
        // Do not alter interrupt grants in this attempt, including on failure.
        if enable & OC_AND_MIE != OC_AND_MIE {
            return NoRequest(NotificationMasked);
        }
        if io.binding() != Some(PRIMARY) || sample(io) != Some(first) {
            return NoRequest(UnreadableOrChanged);
        }
        let Some(mut last) = io.monotonic_ms().filter(|&t| t >= ready && t < deadline) else {
            return NoRequest(Timing);
        };
        self.consumed = true;
        // Write only the command bit. Never read-modify-write HcCommandStatus.
        if !io.write32(COMMAND_STATUS, OCR) {
            return StopAfterRequest(WriteUncertain);
        }
        let mut cleared = false;
        for _ in 0..MAX_POLLS {
            let Some(next) = last.checked_add(POLL_MS).filter(|&t| t < deadline) else {
                return StopAfterRequest(NoStableAcknowledgment);
            };
            if !io.wait_until_ms(next, deadline) {
                return StopAfterRequest(Timing);
            }
            let Some(before) = io.monotonic_ms().filter(|&t| t >= next && t < deadline) else {
                return StopAfterRequest(Timing);
            };
            let Some(current) = sample(io).filter(|s| s.revision == first.revision) else {
                return StopAfterRequest(UnreadableOrChanged);
            };
            let Some(after) = io.monotonic_ms().filter(|&t| t >= before && t < deadline) else {
                return StopAfterRequest(Timing);
            };
            last = after;
            if current.legacy {
                return StopAfterRequest(LegacyEnabled);
            }
            if current.routed && cleared {
                return StopAfterRequest(OwnershipReasserted);
            }
            if !current.routed {
                if cleared {
                    return Outcome::AcknowledgedOnly;
                }
                cleared = true;
            }
        }
        StopAfterRequest(NoStableAcknowledgment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;
    struct Fake {
        ms: u64,
        reads_after_write: usize,
        clear_at: usize,
        reassert: bool,
        mask: u32,
        legacy: bool,
        after_legacy: bool,
        wrong: bool,
        drift_after_write: bool,
        write_ok: bool,
        stalled: bool,
        slow_sample: bool,
        writes: Vec<(u16, u32)>,
    }
    impl Default for Fake {
        fn default() -> Self {
            Self {
                ms: 0,
                reads_after_write: 0,
                clear_at: 2,
                reassert: false,
                mask: OC_AND_MIE,
                legacy: false,
                after_legacy: false,
                wrong: false,
                drift_after_write: false,
                write_ok: true,
                stalled: false,
                slow_sample: false,
                writes: Vec::new(),
            }
        }
    }
    impl Io for Fake {
        fn binding(&mut self) -> Option<Binding> {
            if self.wrong || self.drift_after_write && !self.writes.is_empty() {
                return Some(Binding {
                    bdf: (0, 0x0c, 1),
                    ..PRIMARY
                });
            }
            Some(PRIMARY)
        }
        fn read32(&mut self, off: u16) -> Option<u32> {
            Some(match off {
                REV => 0x110,
                CONTROL => {
                    if self.writes.is_empty() {
                        return Some(IR);
                    }
                    self.reads_after_write += 1;
                    if self.slow_sample {
                        self.ms += BUDGET_MS;
                    }
                    if self.reads_after_write < self.clear_at
                        || self.reassert && self.reads_after_write > self.clear_at
                    {
                        IR
                    } else {
                        0
                    }
                }
                LEGACY_CONTROL => {
                    u32::from(self.legacy || self.after_legacy && !self.writes.is_empty())
                }
                INTERRUPT_ENABLE => self.mask,
                _ => panic!("unexpected read at {off:#x}"),
            })
        }
        fn write32(&mut self, off: u16, value: u32) -> bool {
            self.writes.push((off, value));
            self.write_ok
        }
        fn monotonic_ms(&mut self) -> Option<u64> {
            Some(self.ms)
        }
        fn wait_until_ms(&mut self, earliest: u64, _: u64) -> bool {
            if !self.stalled {
                self.ms = earliest;
            }
            true
        }
    }
    #[test]
    fn exact_single_command_and_two_clear_observations() {
        let mut io = Fake::default();
        let mut attempt = Attempt::default();
        assert_eq!(attempt.run(&mut io), Outcome::AcknowledgedOnly);
        assert_eq!(io.writes, [(8, 8)]);
        assert_eq!(io.reads_after_write, 3);
        assert_eq!(attempt.run(&mut io), Outcome::AlreadyAttempted);
        assert_eq!(io.writes, [(8, 8)]);
    }
    #[test]
    fn unsafe_baselines_never_write() {
        for (mut io, reason) in [
            (
                Fake {
                    wrong: true,
                    ..Fake::default()
                },
                Refusal::UnreadableOrChanged,
            ),
            (
                Fake {
                    mask: 1 << 30,
                    ..Fake::default()
                },
                Refusal::NotificationMasked,
            ),
            (
                Fake {
                    mask: u32::MAX,
                    ..Fake::default()
                },
                Refusal::UnreadableOrChanged,
            ),
            (
                Fake {
                    legacy: true,
                    ..Fake::default()
                },
                Refusal::LegacyEnabled,
            ),
            (
                Fake {
                    stalled: true,
                    ..Fake::default()
                },
                Refusal::Timing,
            ),
            (
                Fake {
                    ms: u64::MAX,
                    ..Fake::default()
                },
                Refusal::Timing,
            ),
        ] {
            assert_eq!(Attempt::default().run(&mut io), Outcome::NoRequest(reason));
            assert!(io.writes.is_empty());
        }
    }
    #[test]
    fn stops_after_a_failed_or_ambiguous_request() {
        for (mut io, reason) in [
            (
                Fake {
                    write_ok: false,
                    ..Fake::default()
                },
                Refusal::WriteUncertain,
            ),
            (
                Fake {
                    clear_at: usize::MAX,
                    ..Fake::default()
                },
                Refusal::NoStableAcknowledgment,
            ),
            (
                Fake {
                    clear_at: MAX_POLLS,
                    ..Fake::default()
                },
                Refusal::NoStableAcknowledgment,
            ),
            (
                Fake {
                    reassert: true,
                    ..Fake::default()
                },
                Refusal::OwnershipReasserted,
            ),
            (
                Fake {
                    after_legacy: true,
                    ..Fake::default()
                },
                Refusal::LegacyEnabled,
            ),
            (
                Fake {
                    drift_after_write: true,
                    ..Fake::default()
                },
                Refusal::UnreadableOrChanged,
            ),
            (
                Fake {
                    slow_sample: true,
                    ..Fake::default()
                },
                Refusal::Timing,
            ),
        ] {
            let mut attempt = Attempt::default();
            assert_eq!(attempt.run(&mut io), Outcome::StopAfterRequest(reason));
            assert!(io.reads_after_write <= MAX_POLLS);
            assert_eq!(attempt.run(&mut io), Outcome::AlreadyAttempted);
            assert_eq!(io.writes, [(COMMAND_STATUS, OCR)]);
        }
    }
}
