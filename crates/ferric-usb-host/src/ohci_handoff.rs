// SPDX-License-Identifier: GPL-2.0-only
//! Offline firmware-handoff experiment. No native backend or USB activation.

const PRIMARY: Identity = Identity {
    bdf: (0, 0x0c, 0),
    id: 0x0035_1033,
    class_rev: 0x0c03_1041,
    bar: 0xf7eb_f000,
};
const MEM_AND_MASTER: u16 = 6;
const IR: u32 = 1 << 8;
const LEGACY_PRESENT: u32 = 1 << 8;
const MAX_POLLS: usize = 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Identity {
    bdf: (u8, u8, u8),
    id: u32,
    class_rev: u32,
    bar: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Sample {
    // The backend must bind these to 00:0c.0 and validate sibling apertures
    // and absence of a competing resident. The mock supplies scenarios only.
    identity: Identity,
    topology_clear: bool,
    command: u16,
    revision: u32,
    control: u32,
    legacy: Option<u32>,
}

impl Sample {
    fn decode(self) -> Option<Flags> {
        if self.identity != PRIMARY
            || !self.topology_clear
            || self.command == u16::MAX
            || self.command & MEM_AND_MASTER != MEM_AND_MASTER
            || self.revision & !LEGACY_PRESENT != 0x10
            || self.control == u32::MAX
        {
            return None;
        }
        let emulation = match (self.revision & LEGACY_PRESENT != 0, self.legacy) {
            (false, None) => false,
            (true, Some(v)) if v != u32::MAX => v & 1 != 0,
            _ => return None,
        };
        Some(Flags {
            ir: self.control & IR != 0,
            emulation,
        })
    }

    fn same_bus(self, initial: Self) -> bool {
        self.identity == initial.identity
            && self.topology_clear
            && self.command == initial.command
            && self.revision == initial.revision
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Flags {
    ir: bool,
    emulation: bool,
}

trait Fixture {
    fn observe(&mut self) -> Option<Sample>;
    // An ambiguous result consumes the attempt; never retry this call.
    fn request_release_once(&mut self) -> bool;
    // Simulated poll interval. A native backend would also need an
    // independently bounded elapsed-time budget and reviewed resource checks.
    fn next_poll(&mut self) -> bool;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Outcome {
    NoRequest(NoRequest),
    StopAfterRequest(AfterRequest),
    AcknowledgedOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NoRequest {
    InvalidBaseline,
    UnstableBaseline,
    NotFirmwareRouted,
    LegacyOnly,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AfterRequest {
    RequestUncertain,
    PollUnavailable,
    EvidenceChanged,
    OwnershipReasserted,
    LegacyStillEnabled,
    NoStableAcknowledgment,
}

fn run_once(f: &mut impl Fixture) -> Outcome {
    let invalid = Outcome::NoRequest(NoRequest::InvalidBaseline);
    let Some(first) = f.observe() else {
        return invalid;
    };
    let Some(flags) = first.decode() else {
        return invalid;
    };
    let Some(second) = f.observe() else {
        return invalid;
    };
    if second.decode().is_none() {
        return invalid;
    }
    if first != second {
        return Outcome::NoRequest(NoRequest::UnstableBaseline);
    }
    if !flags.ir {
        return Outcome::NoRequest(if flags.emulation {
            NoRequest::LegacyOnly
        } else {
            NoRequest::NotFirmwareRouted
        });
    }
    if !f.request_release_once() {
        return Outcome::StopAfterRequest(AfterRequest::RequestUncertain);
    }
    let mut cleared = false;
    for _ in 0..MAX_POLLS {
        if !f.next_poll() {
            return Outcome::StopAfterRequest(AfterRequest::PollUnavailable);
        }
        let Some(sample) = f.observe() else {
            return Outcome::StopAfterRequest(AfterRequest::PollUnavailable);
        };
        let Some(flags) = sample.decode().filter(|_| sample.same_bus(first)) else {
            return Outcome::StopAfterRequest(AfterRequest::EvidenceChanged);
        };
        if flags.ir && cleared {
            return Outcome::StopAfterRequest(AfterRequest::OwnershipReasserted);
        }
        if !flags.ir {
            if flags.emulation {
                return Outcome::StopAfterRequest(AfterRequest::LegacyStillEnabled);
            }
            if cleared {
                return Outcome::AcknowledgedOnly;
            }
            cleared = true;
        }
    }
    Outcome::StopAfterRequest(AfterRequest::NoStableAcknowledgment)
}

use std::{collections::VecDeque, vec::Vec};

const OWNED: Sample = Sample {
    identity: PRIMARY,
    topology_clear: true,
    command: 6,
    revision: 0x110,
    control: IR,
    legacy: Some(0),
};
const CLEAR: Sample = Sample {
    control: 0,
    ..OWNED
};

struct Mock {
    samples: VecDeque<Option<Sample>>,
    trace: Vec<&'static str>,
    request_ok: bool,
    poll_ok: bool,
}
impl Mock {
    fn new(samples: impl IntoIterator<Item = Option<Sample>>) -> Self {
        Self {
            samples: samples.into_iter().collect(),
            trace: Vec::new(),
            request_ok: true,
            poll_ok: true,
        }
    }
    fn requests(&self) -> usize {
        self.trace.iter().filter(|&&s| s == "request").count()
    }
}
impl Fixture for Mock {
    fn observe(&mut self) -> Option<Sample> {
        self.trace.push("read");
        self.samples.pop_front().flatten()
    }
    fn request_release_once(&mut self) -> bool {
        self.trace.push("request");
        self.request_ok
    }
    fn next_poll(&mut self) -> bool {
        self.trace.push("poll");
        self.poll_ok
    }
}

#[test]
fn two_clear_samples_after_one_request_are_evidence_only() {
    let mut m = Mock::new([OWNED, OWNED, OWNED, CLEAR, CLEAR].map(Some));
    assert_eq!(run_once(&mut m), Outcome::AcknowledgedOnly);
    assert_eq!(
        m.trace,
        [
            "read", "read", "request", "poll", "read", "poll", "read", "poll", "read"
        ]
    );
}
#[test]
fn refusal_before_any_request() {
    for (s, expected) in [
        (
            Sample {
                legacy: Some(1),
                ..CLEAR
            },
            NoRequest::LegacyOnly,
        ),
        (CLEAR, NoRequest::NotFirmwareRouted),
        (
            Sample {
                command: 2,
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
        (
            Sample {
                command: u16::MAX,
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
        (
            Sample {
                identity: Identity {
                    bdf: (0, 0x0c, 1),
                    ..PRIMARY
                },
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
        (
            Sample {
                legacy: None,
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
        (
            Sample {
                control: u32::MAX,
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
        (
            Sample {
                topology_clear: false,
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
        (
            Sample {
                identity: Identity {
                    bar: 0xf7eb_e000,
                    ..PRIMARY
                },
                ..OWNED
            },
            NoRequest::InvalidBaseline,
        ),
    ] {
        let mut m = Mock::new([Some(s); 2]);
        assert_eq!(run_once(&mut m), Outcome::NoRequest(expected));
        assert_eq!(m.requests(), 0);
    }
    let mut m = Mock::new([Some(OWNED), Some(CLEAR)]);
    assert_eq!(
        run_once(&mut m),
        Outcome::NoRequest(NoRequest::UnstableBaseline)
    );
    assert_eq!(m.requests(), 0);
}
#[test]
fn timeout_is_bounded_and_one_clear_sample_is_not_enough() {
    for last_clear in [false, true] {
        let mut samples = [Some(OWNED); 2 + MAX_POLLS];
        if last_clear {
            samples[1 + MAX_POLLS] = Some(CLEAR);
        }
        let mut m = Mock::new(samples);
        assert_eq!(
            run_once(&mut m),
            Outcome::StopAfterRequest(AfterRequest::NoStableAcknowledgment)
        );
        assert_eq!(m.requests(), 1);
        assert_eq!(m.trace.len(), 3 + 2 * MAX_POLLS);
    }
}
#[test]
fn reassertion_legacy_only_pci_drift_and_unreadable_stop() {
    for (post, expected) in [
        (
            [Some(CLEAR), Some(OWNED)],
            AfterRequest::OwnershipReasserted,
        ),
        (
            [
                Some(Sample {
                    legacy: Some(1),
                    ..CLEAR
                }),
                Some(CLEAR),
            ],
            AfterRequest::LegacyStillEnabled,
        ),
        (
            [
                Some(Sample {
                    command: 7,
                    ..CLEAR
                }),
                Some(CLEAR),
            ],
            AfterRequest::EvidenceChanged,
        ),
        ([None, Some(CLEAR)], AfterRequest::PollUnavailable),
    ] {
        let mut m = Mock::new([Some(OWNED); 2].into_iter().chain(post));
        assert_eq!(run_once(&mut m), Outcome::StopAfterRequest(expected));
        assert_eq!(m.requests(), 1);
    }
}
#[test]
fn ambiguous_request_and_poll_failure_do_not_retry() {
    let mut m = Mock::new([Some(OWNED); 2]);
    m.request_ok = false;
    assert_eq!(
        run_once(&mut m),
        Outcome::StopAfterRequest(AfterRequest::RequestUncertain)
    );
    assert_eq!(m.trace, ["read", "read", "request"]);
    let mut m = Mock::new([Some(OWNED); 2]);
    m.poll_ok = false;
    assert_eq!(
        run_once(&mut m),
        Outcome::StopAfterRequest(AfterRequest::PollUnavailable)
    );
    assert_eq!(m.trace, ["read", "read", "request", "poll"]);
}
