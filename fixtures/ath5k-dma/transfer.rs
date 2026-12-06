//! Bounded transfer orchestration for a future test-only DOS resident.
//! This module has no live device or persistence implementation.

use super::{Id, MAX_ELAPSED_TICKS, MapDigest, PAYLOAD_LEN, Phase, Session};

use super::transfer_log::{LogIo, TransferLog};

const MAX_CLOCK_SAMPLES: u32 = 32_768;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Start {
    pub boot: Id,
    pub run: Id,
    pub token: Id,
    pub map: MapDigest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Stage {
    Authorized = 1,
    MasteringVerified = 2,
    BeforeArmRx = 3,
    RxArmed = 4,
    BeforeTx = 5,
    TxSubmitted = 6,
    TxCompleted = 7,
    RxCompleted = 8,
    BeforeStop = 9,
    StopObservedPendingRecovery = 10,
}

/// Fixed FDC1 checkpoint record. No private start token is serialized.
pub const CHECKPOINT_SIZE: usize = 76;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Checkpoint {
    pub stage: Stage,
    pub elapsed_ticks: u32,
    pub boot: Id,
    pub run: Id,
    pub map: MapDigest,
}

impl Checkpoint {
    pub fn encode(self) -> [u8; CHECKPOINT_SIZE] {
        let mut out = [0; CHECKPOINT_SIZE];
        out[..4].copy_from_slice(b"FDC1");
        out[4] = self.stage as u8; // sequence
        out[5] = self.stage as u8; // stage ID (identical for v1)
        out[8..12].copy_from_slice(&self.elapsed_ticks.to_le_bytes());
        out[12..28].copy_from_slice(&self.boot);
        out[28..44].copy_from_slice(&self.run);
        out[44..76].copy_from_slice(&self.map);
        out
    }
}

fn mark(
    log: &mut TransferLog,
    p: &mut impl Platform,
    start: Start,
    elapsed_ticks: u32,
    stage: Stage,
) -> Result<(), Fault> {
    log.append(
        p,
        Checkpoint {
            stage,
            elapsed_ticks,
            boot: start.boot,
            run: start.run,
            map: start.map,
        },
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    // An ambiguous or failed operation. No further platform calls are made.
    Platform,
    Deadline,
    Refused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Completion {
    pub advanced: bool,
    pub frames: u32,
}

pub struct Received {
    pub completion: Completion,
    pub bytes: [u8; PAYLOAD_LEN],
}

pub struct Stop {
    pub engine_idle: bool,
    pub mastering_off: bool,
    pub guards_intact: bool,
    pub map: MapDigest,
}

/// No method may block indefinitely. No backend may expose a release path
/// on this test boot. The runner separately enforces the scratch log protocol.
pub trait Platform: LogIo {
    fn elapsed_ticks(&mut self) -> Result<u32, Fault>;
    // Revalidate the measured snapshot, verified lock and mastering-off state,
    // not the caller's assertions. The implementation must perform no starts.
    fn recheck_prepared(&mut self, expected_map: MapDigest) -> Result<(), Fault>;
    fn enable_and_verify_mastering(&mut self) -> Result<bool, Fault>;
    fn arm_one_rx(&mut self) -> Result<(), Fault>;
    fn submit_one_tx(&mut self, bytes: [u8; PAYLOAD_LEN]) -> Result<(), Fault>;
    fn poll_tx(&mut self) -> Result<Option<Completion>, Fault>;
    fn poll_rx(&mut self) -> Result<Option<Received>, Fault>;
    fn stop_retaining(&mut self) -> Result<Stop, Fault>;
}

struct Budget {
    last: u32,
    samples: u32,
}

impl Budget {
    fn tick(&mut self, p: &mut impl Platform) -> Result<u32, Fault> {
        if self.samples == MAX_CLOCK_SAMPLES {
            return Err(Fault::Deadline);
        }
        self.samples += 1;
        let now = p.elapsed_ticks()?;
        if now < self.last || now >= MAX_ELAPSED_TICKS {
            return Err(Fault::Deadline);
        }
        self.last = now;
        Ok(now)
    }
}

/// No blind re-entry or retry: on failure, no further platform operation is
/// issued and the boot remains retained. A responsive-error recovery path
/// would require a separate reviewed mechanism. A successful return is
/// only the local half of the result, still pending independent peer evidence.
pub fn run(s: &mut Session, p: &mut impl Platform, start: Start) -> Result<(), Fault> {
    let result = run_inner(s, p, start);
    if result.is_err() {
        s.abort();
    }
    result
}

fn run_inner(s: &mut Session, p: &mut impl Platform, start: Start) -> Result<(), Fault> {
    if s.phase() != Phase::Prepared {
        return Err(Fault::Refused);
    }
    // Check the token before even entering the platform. This transition
    // consumes it but does not yet imply a real mastering write.
    s.start_attempt(start.boot, start.run, start.token, start.map)
        .map_err(|_| Fault::Refused)?;
    let mut time = Budget {
        last: 0,
        samples: 0,
    };
    let mut log = TransferLog::new();
    time.tick(p)?;
    p.recheck_prepared(start.map)?;
    time.tick(p)?;
    mark(&mut log, p, start, time.last, Stage::Authorized)?;
    time.tick(p)?;
    let mastering = p.enable_and_verify_mastering()?;
    let bytes = s
        .begin_tx(time.tick(p)?, mastering)
        .map_err(|_| Fault::Refused)?;
    mark(&mut log, p, start, time.last, Stage::MasteringVerified)?;
    time.tick(p)?;
    mark(&mut log, p, start, time.last, Stage::BeforeArmRx)?;
    time.tick(p)?;
    p.arm_one_rx()?;
    time.tick(p)?;
    mark(&mut log, p, start, time.last, Stage::RxArmed)?;
    time.tick(p)?;
    mark(&mut log, p, start, time.last, Stage::BeforeTx)?;
    time.tick(p)?;
    p.submit_one_tx(bytes)?;
    time.tick(p)?;
    mark(&mut log, p, start, time.last, Stage::TxSubmitted)?;

    let (tx, now) = loop {
        time.tick(p)?;
        let observation = p.poll_tx()?;
        let now = time.tick(p)?;
        if let Some(tx) = observation {
            break (tx, now);
        }
    };
    s.tx_completed(now, tx.advanced, tx.frames)
        .map_err(|_| Fault::Refused)?;
    mark(&mut log, p, start, time.last, Stage::TxCompleted)?;

    let (rx, now) = loop {
        time.tick(p)?;
        let observation = p.poll_rx()?;
        let now = time.tick(p)?;
        if let Some(rx) = observation {
            break (rx, now);
        }
    };
    s.rx_completed(now, rx.completion.advanced, rx.completion.frames, &rx.bytes)
        .map_err(|_| Fault::Refused)?;
    mark(&mut log, p, start, time.last, Stage::RxCompleted)?;
    time.tick(p)?;
    mark(&mut log, p, start, time.last, Stage::BeforeStop)?;
    time.tick(p)?;
    let stop = p.stop_retaining()?;
    let observed_at = time.tick(p)?;
    if !stop.engine_idle || !stop.mastering_off || !stop.guards_intact || stop.map != start.map {
        return Err(Fault::Refused);
    }
    mark(
        &mut log,
        p,
        start,
        time.last,
        Stage::StopObservedPendingRecovery,
    )?;
    s.verified_stop(
        observed_at,
        stop.engine_idle,
        stop.mastering_off,
        stop.guards_intact,
        stop.map,
    )
    .map_err(|_| Fault::Refused)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::{Direction, payload};
    use std::vec::Vec;

    const START: Start = Start {
        boot: [1; 16],
        run: [2; 16],
        token: [3; 16],
        map: [4; 32],
    };

    #[derive(Debug, Eq, PartialEq)]
    enum Call {
        Clock,
        Recheck,
        CreateLog,
        WriteLog(u8),
        CommitLog,
        CloseLog,
        Master,
        ArmRx,
        SubmitTx,
        PollTx,
        PollRx,
        Stop,
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<Call>,
        fail_at: usize,
        ticks: u32,
        clock_step: u32,
        bad_rx: bool,
        bad_stop: bool,
        no_master: bool,
        tx_pending: bool,
        rx_pending: bool,
        regress_at: usize,
        short_log_write: bool,
    }

    impl Fake {
        fn call(&mut self, c: Call) -> Result<(), Fault> {
            self.calls.push(c);
            if self.calls.len() == self.fail_at {
                Err(Fault::Platform)
            } else {
                Ok(())
            }
        }
    }

    impl LogIo for Fake {
        fn create_new_log(&mut self) -> Result<(), Fault> {
            self.call(Call::CreateLog)
        }
        fn write_log_record(&mut self, bytes: &[u8; CHECKPOINT_SIZE]) -> Result<usize, Fault> {
            assert_eq!(&bytes[..4], b"FDC1");
            assert_eq!(bytes[4], bytes[5]);
            assert_eq!(&bytes[8..12], &self.ticks.to_le_bytes());
            assert_eq!(&bytes[12..28], &START.boot);
            assert_eq!(&bytes[28..44], &START.run);
            assert_eq!(&bytes[44..], &START.map);
            self.call(Call::WriteLog(bytes[4]))?;
            Ok(if self.short_log_write {
                CHECKPOINT_SIZE - 1
            } else {
                CHECKPOINT_SIZE
            })
        }
        fn commit_log_record(&mut self) -> Result<(), Fault> {
            self.call(Call::CommitLog)
        }
        fn close_log(&mut self) -> Result<(), Fault> {
            self.call(Call::CloseLog)
        }
    }

    impl Platform for Fake {
        fn elapsed_ticks(&mut self) -> Result<u32, Fault> {
            self.call(Call::Clock)?;
            self.ticks += self.clock_step;
            if self.calls.len() == self.regress_at {
                return Ok(0);
            }
            Ok(self.ticks)
        }
        fn recheck_prepared(&mut self, map: MapDigest) -> Result<(), Fault> {
            assert_eq!(map, START.map);
            self.call(Call::Recheck)
        }
        fn enable_and_verify_mastering(&mut self) -> Result<bool, Fault> {
            self.call(Call::Master)?;
            Ok(!self.no_master)
        }
        fn arm_one_rx(&mut self) -> Result<(), Fault> {
            self.call(Call::ArmRx)
        }
        fn submit_one_tx(&mut self, bytes: [u8; PAYLOAD_LEN]) -> Result<(), Fault> {
            assert_eq!(bytes, payload(START.run, Direction::DosToPeer));
            self.call(Call::SubmitTx)
        }
        fn poll_tx(&mut self) -> Result<Option<Completion>, Fault> {
            self.call(Call::PollTx)?;
            Ok((!self.tx_pending).then_some(Completion {
                advanced: true,
                frames: 1,
            }))
        }
        fn poll_rx(&mut self) -> Result<Option<Received>, Fault> {
            self.call(Call::PollRx)?;
            assert!(self.calls.contains(&Call::ArmRx));
            if self.rx_pending {
                return Ok(None);
            }
            let mut bytes = payload(START.run, Direction::PeerToDos);
            if self.bad_rx {
                bytes[63] ^= 1;
            }
            Ok(Some(Received {
                completion: Completion {
                    advanced: true,
                    frames: 1,
                },
                bytes,
            }))
        }
        fn stop_retaining(&mut self) -> Result<Stop, Fault> {
            self.call(Call::Stop)?;
            Ok(Stop {
                engine_idle: !self.bad_stop,
                mastering_off: true,
                guards_intact: true,
                map: START.map,
            })
        }
    }

    fn session() -> Session {
        Session::prepared(START.boot, START.run, START.token, START.map).unwrap()
    }

    #[test]
    fn checkpoint_has_fixed_wire_shape_and_no_token() {
        let bytes = Checkpoint {
            stage: Stage::StopObservedPendingRecovery,
            elapsed_ticks: 179,
            boot: START.boot,
            run: START.run,
            map: START.map,
        }
        .encode();
        assert_eq!(&bytes[..12], b"FDC1\x0a\x0a\0\0\xb3\0\0\0");
        assert_eq!(&bytes[12..28], &START.boot);
        assert_eq!(&bytes[28..44], &START.run);
        assert_eq!(&bytes[44..], &START.map);
    }

    #[test]
    fn success_has_exact_order_and_is_not_replayable() {
        use Call::*;

        let mut p = Fake::default();
        let mut s = session();
        assert_eq!(run(&mut s, &mut p, START), Ok(()));
        assert_eq!(s.phase(), Phase::CompletedPendingRecovery);
        let mut significant = p.calls.iter().filter(|c| **c != Clock);
        for expected in [
            Recheck,
            CreateLog,
            WriteLog(1),
            CommitLog,
            Master,
            WriteLog(2),
            CommitLog,
            WriteLog(3),
            CommitLog,
            ArmRx,
            WriteLog(4),
            CommitLog,
            WriteLog(5),
            CommitLog,
            SubmitTx,
            WriteLog(6),
            CommitLog,
            PollTx,
            WriteLog(7),
            CommitLog,
            PollRx,
            WriteLog(8),
            CommitLog,
            WriteLog(9),
            CommitLog,
            Stop,
            WriteLog(10),
            CommitLog,
            CloseLog,
        ] {
            assert_eq!(significant.next(), Some(&expected));
        }
        assert_eq!(significant.next(), None);
        let count = p.calls.len();
        assert_eq!(run(&mut s, &mut p, START), Err(Fault::Refused));
        assert_eq!(p.calls.len(), count);
        assert_eq!(s.phase(), Phase::CompletedPendingRecovery);
    }

    #[test]
    fn every_platform_failure_stops_immediately_and_prevents_reentry() {
        let mut good = Fake::default();
        run(&mut session(), &mut good, START).unwrap();
        for fail_at in 1..=good.calls.len() {
            let mut p = Fake {
                fail_at,
                ..Fake::default()
            };
            let mut s = session();
            assert_eq!(run(&mut s, &mut p, START), Err(Fault::Platform));
            assert_eq!(p.calls, good.calls[..fail_at]);
            assert_eq!(s.phase(), Phase::StopUnverifiable);
            assert_eq!(run(&mut s, &mut p, START), Err(Fault::Refused));
            assert_eq!(p.calls.len(), fail_at);
        }
    }

    #[test]
    fn short_write_never_commits_or_starts_mastering() {
        let mut p = Fake {
            short_log_write: true,
            ..Fake::default()
        };
        let mut s = session();
        assert_eq!(run(&mut s, &mut p, START), Err(Fault::Platform));
        assert_eq!(p.calls.last(), Some(&Call::WriteLog(1)));
        assert!(!p.calls.contains(&Call::CommitLog));
        assert!(!p.calls.contains(&Call::Master));
        assert_eq!(s.phase(), Phase::StopUnverifiable);
    }

    #[test]
    fn wrong_token_performs_no_platform_calls() {
        let mut p = Fake::default();
        let mut s = session();
        assert_eq!(
            run(
                &mut s,
                &mut p,
                Start {
                    token: [9; 16],
                    ..START
                }
            ),
            Err(Fault::Refused)
        );
        assert!(p.calls.is_empty());
        assert_eq!(s.phase(), Phase::RefusedBeforeStart);
    }

    #[test]
    fn deadlines_stop_polling_even_with_a_frozen_clock() {
        for clock_step in [0, 1] {
            let mut p = Fake {
                clock_step,
                tx_pending: true,
                ..Fake::default()
            };
            let mut s = session();
            assert_eq!(run(&mut s, &mut p, START), Err(Fault::Deadline));
            assert!(p.calls.contains(&Call::PollTx));
            assert!(!p.calls.contains(&Call::PollRx));
            assert_eq!(s.phase(), Phase::StopUnverifiable);
        }
    }

    #[test]
    fn rx_wait_and_clock_regression_cannot_reach_stop() {
        let mut p = Fake {
            rx_pending: true,
            clock_step: 1,
            ..Fake::default()
        };
        assert_eq!(run(&mut session(), &mut p, START), Err(Fault::Deadline));
        assert!(p.calls.contains(&Call::PollRx));
        assert!(!p.calls.contains(&Call::Stop));

        let mut p = Fake {
            clock_step: 1,
            regress_at: 3,
            ..Fake::default()
        };
        assert_eq!(run(&mut session(), &mut p, START), Err(Fault::Deadline));
        assert_eq!(p.calls, [Call::Clock, Call::Recheck, Call::Clock]);
    }

    #[test]
    fn bad_mastering_or_receive_or_stop_cannot_emit_success_checkpoint() {
        for mut p in [
            Fake {
                no_master: true,
                ..Fake::default()
            },
            Fake {
                bad_rx: true,
                ..Fake::default()
            },
            Fake {
                bad_stop: true,
                ..Fake::default()
            },
        ] {
            let mut s = session();
            assert_eq!(run(&mut s, &mut p, START), Err(Fault::Refused));
            assert!(!p.calls.contains(&Call::WriteLog(10)));
            assert_eq!(s.phase(), Phase::StopUnverifiable);
        }
    }
}
