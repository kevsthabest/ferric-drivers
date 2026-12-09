//! Bounded transfer orchestration for a future test-only DOS resident.
//! This module has no live device or persistence implementation.

use super::{Id, MAX_ELAPSED_TICKS, MapDigest, PAYLOAD_LEN, Session};

use super::foreground::{ACK_MAGIC, ACK_SIZE, Acked, Mailbox};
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
/// on this test boot. Engine operations cannot require DOS I/O.
pub trait Engine {
    fn elapsed_ticks(&mut self) -> Result<u32, Fault>;
    // Revalidate the measured snapshot, verified lock and mastering-off state,
    // not the caller's assertions. The implementation must perform no starts.
    fn recheck_prepared(&mut self, expected_map: MapDigest) -> Result<(), Fault>;
    // Foreground storage creates a gap after recheck_prepared. A real backend
    // must verify its ownership and unchanged start conditions at this call,
    // before any write. The sequencing model does not attest these conditions.
    fn enable_and_verify_mastering(&mut self) -> Result<bool, Fault>;
    fn arm_one_rx(&mut self) -> Result<(), Fault>;
    fn submit_one_tx(&mut self, bytes: [u8; PAYLOAD_LEN]) -> Result<(), Fault>;
    fn poll_tx(&mut self) -> Result<Option<Completion>, Fault>;
    fn poll_rx(&mut self) -> Result<Option<Received>, Fault>;
    fn stop_retaining(&mut self) -> Result<Stop, Fault>;
}

pub trait Platform: Engine + LogIo {}
impl<T: Engine + LogIo> Platform for T {}

struct Budget {
    last: u32,
    samples: u32,
}

impl Budget {
    fn tick(&mut self, p: &mut impl Engine) -> Result<u32, Fault> {
        if self.samples == MAX_CLOCK_SAMPLES {
            return Err(Fault::Deadline);
        }
        self.samples += 1;
        let now = p.elapsed_ticks()?;
        self.observe(now)
    }

    fn observe(&mut self, now: u32) -> Result<u32, Fault> {
        if now < self.last || now >= MAX_ELAPSED_TICKS {
            return Err(Fault::Deadline);
        }
        self.last = now;
        Ok(now)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    /// One bounded poll found nothing yet. No foreground write is needed.
    PollAgain,
    /// Return to the foreground. Only an exact acknowledgement allows a step.
    Checkpoint([u8; CHECKPOINT_SIZE]),
}

enum Cursor {
    Recheck,
    Ready(CursorStep),
    Pending { next: AfterAck },
    Finished,
    Failed,
}

enum AfterAck {
    Step(CursorStep),
    Finish { evidence: Stop, observed_at: u32 },
}

#[derive(Clone, Copy)]
enum CursorStep {
    Master,
    BeforeArmRx,
    ArmRx,
    BeforeTx,
    Tx,
    PollTx,
    PollRx,
    BeforeStop,
    Stop,
}

/// Offline sequencing model. The mutable engine and session stay bound to
/// one attempt. No resident, device implementation, DOS I/O or unload path.
pub struct Resumable<'a, E: Engine> {
    session: &'a mut Session,
    engine: &'a mut E,
    boot: Id,
    run: Id,
    map: MapDigest,
    time: Budget,
    watchdog_last: Option<u32>,
    mailbox: Mailbox,
    cursor: Cursor,
    tx: [u8; PAYLOAD_LEN],
}

impl<'a, E: Engine> Resumable<'a, E> {
    pub fn start(session: &'a mut Session, engine: &'a mut E, start: Start) -> Result<Self, Fault> {
        session
            .start_attempt(start.boot, start.run, start.token, start.map)
            .map_err(|_| Fault::Refused)?;
        let mailbox = Mailbox::new(start.boot, start.run, start.map)?;
        Ok(Self {
            session,
            engine,
            boot: start.boot,
            run: start.run,
            map: start.map,
            time: Budget {
                last: 0,
                samples: 0,
            },
            watchdog_last: None,
            mailbox,
            cursor: Cursor::Recheck,
            tx: [0; PAYLOAD_LEN],
        })
    }

    /// Call on lost foreground or transport. Never try another operation.
    pub fn abort(&mut self) {
        self.mailbox.abort();
        self.session.abort();
        self.cursor = Cursor::Failed;
    }

    /// A trusted watchdog can expire a parked transfer without calling the
    /// engine. The resident must supply the same clock as Engine::elapsed_ticks.
    pub fn check_time(&mut self, now: u32) -> Result<(), Fault> {
        let result = self
            .time
            .observe(now)
            .and_then(|_| self.mailbox.check_time(now));
        if result.is_err() {
            self.abort();
        }
        result
    }

    /// Offline seam for a second, independent elapsed clock, with both
    /// clocks expressed in the same tick units over the same attempt epoch.
    /// Neither source extends the other. The service must deliver one
    /// observation per independent tick, not duplicate callbacks within
    /// a tick. `None` means it could not establish a valid sample. This
    /// makes no platform calls.
    ///
    /// The target must arrange periodic serialized calls even while DOS is
    /// stalled. It must not use this model from an unsynchronized IRQ or
    /// derive `independent_elapsed` from the engine's clock or DOS callbacks.
    /// Expiry only latches refusal and retention; it does not stop hardware.
    pub fn service_watchdog(
        &mut self,
        engine_elapsed: u32,
        independent_elapsed: Option<u32>,
    ) -> Result<(), Fault> {
        match self.cursor {
            Cursor::Finished => return Ok(()),
            Cursor::Failed => return Err(Fault::Refused),
            _ => {}
        }
        let Some(now) = independent_elapsed else {
            self.abort();
            return Err(Fault::Deadline);
        };
        if self.watchdog_last.is_some_and(|last| now <= last) || now >= MAX_ELAPSED_TICKS {
            self.abort();
            return Err(Fault::Deadline);
        }
        self.watchdog_last = Some(now);
        self.check_time(engine_elapsed)
    }

    fn checkpoint(&mut self, stage: Stage, next: AfterAck) -> Result<Progress, Fault> {
        let now = self.time.last;
        let data = self.mailbox.offer(
            Checkpoint {
                stage,
                elapsed_ticks: now,
                boot: self.boot,
                run: self.run,
                map: self.map,
            },
            now,
        )?;
        self.cursor = Cursor::Pending { next };
        Ok(Progress::Checkpoint(data))
    }

    /// At most one engine operation (clock samples excepted) per call. A
    /// dispatch while waiting for the foreground is a terminal protocol error.
    pub fn step(&mut self) -> Result<Progress, Fault> {
        let result = self.step_inner();
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn step_inner(&mut self) -> Result<Progress, Fault> {
        use Cursor::*;
        use CursorStep as Next;
        if matches!(self.cursor, Pending { .. } | Finished | Failed) {
            return Err(Fault::Refused);
        }
        self.time.tick(self.engine)?;
        let (stage, next) = match self.cursor {
            Recheck => {
                self.engine.recheck_prepared(self.map)?;
                self.time.tick(self.engine)?;
                (Stage::Authorized, Next::Master)
            }
            Ready(Next::Master) => {
                let verified = self.engine.enable_and_verify_mastering()?;
                let now = self.time.tick(self.engine)?;
                self.tx = self
                    .session
                    .begin_tx(now, verified)
                    .map_err(|_| Fault::Refused)?;
                (Stage::MasteringVerified, Next::BeforeArmRx)
            }
            Ready(Next::BeforeArmRx) => (Stage::BeforeArmRx, Next::ArmRx),
            Ready(Next::ArmRx) => {
                self.engine.arm_one_rx()?;
                self.time.tick(self.engine)?;
                (Stage::RxArmed, Next::BeforeTx)
            }
            Ready(Next::BeforeTx) => (Stage::BeforeTx, Next::Tx),
            Ready(Next::Tx) => {
                self.engine.submit_one_tx(self.tx)?;
                self.time.tick(self.engine)?;
                (Stage::TxSubmitted, Next::PollTx)
            }
            Ready(Next::PollTx) => {
                let tx = self.engine.poll_tx()?;
                let now = self.time.tick(self.engine)?;
                let Some(tx) = tx else {
                    return Ok(Progress::PollAgain);
                };
                self.session
                    .tx_completed(now, tx.advanced, tx.frames)
                    .map_err(|_| Fault::Refused)?;
                (Stage::TxCompleted, Next::PollRx)
            }
            Ready(Next::PollRx) => {
                let rx = self.engine.poll_rx()?;
                let now = self.time.tick(self.engine)?;
                let Some(rx) = rx else {
                    return Ok(Progress::PollAgain);
                };
                self.session
                    .rx_completed(now, rx.completion.advanced, rx.completion.frames, &rx.bytes)
                    .map_err(|_| Fault::Refused)?;
                (Stage::RxCompleted, Next::BeforeStop)
            }
            Ready(Next::BeforeStop) => (Stage::BeforeStop, Next::Stop),
            Ready(Next::Stop) => {
                let evidence = self.engine.stop_retaining()?;
                let observed_at = self.time.tick(self.engine)?;
                if !evidence.engine_idle
                    || !evidence.mastering_off
                    || !evidence.guards_intact
                    || evidence.map != self.map
                {
                    return Err(Fault::Refused);
                }
                return self.checkpoint(
                    Stage::StopObservedPendingRecovery,
                    AfterAck::Finish {
                        evidence,
                        observed_at,
                    },
                );
            }
            Pending { .. } | Finished | Failed => return Err(Fault::Refused),
        };
        self.checkpoint(stage, AfterAck::Step(next))
    }

    /// Only the trusted resident supplies time here. No engine calls are
    /// possible on this path, even when the foreground's echo is malformed.
    /// A final echo is local evidence only, not release or drain authority.
    pub fn acknowledge(&mut self, ack: &[u8], now: u32) -> Result<Acked, Fault> {
        let result = self.ack_inner(ack, now);
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn ack_inner(&mut self, ack: &[u8], now: u32) -> Result<Acked, Fault> {
        let Cursor::Pending { next } = core::mem::replace(&mut self.cursor, Cursor::Failed) else {
            return Err(Fault::Refused);
        };
        self.time.observe(now)?;
        let result = self.mailbox.acknowledge(ack, now)?;
        match (result, next) {
            (Acked::Continue, AfterAck::Step(next)) => self.cursor = Cursor::Ready(next),
            (
                Acked::CompletedPendingRecovery,
                AfterAck::Finish {
                    evidence,
                    observed_at,
                },
            ) => {
                self.session
                    .verified_stop(
                        observed_at,
                        evidence.engine_idle,
                        evidence.mastering_off,
                        evidence.guards_intact,
                        evidence.map,
                    )
                    .map_err(|_| Fault::Refused)?;
                self.cursor = Cursor::Finished;
            }
            _ => return Err(Fault::Refused),
        }
        Ok(result)
    }
}

impl<E: Engine> Drop for Resumable<'_, E> {
    fn drop(&mut self) {
        // Dropping without final acknowledgement is not a successful stop.
        if !matches!(self.cursor, Cursor::Finished) {
            self.abort();
        }
    }
}

/// No blind re-entry or retry: on failure, no further platform operation is
/// issued and the boot remains retained. A responsive-error recovery path
/// would require a separate reviewed mechanism. A successful return is
/// only the local half of the result, still pending independent peer evidence.
pub fn run(s: &mut Session, p: &mut impl Platform, start: Start) -> Result<(), Fault> {
    let mut runner = Resumable::start(s, p, start)?;
    let mut log = TransferLog::new();
    loop {
        if let Progress::Checkpoint(bytes) = runner.step()? {
            log.append(runner.engine, &bytes)?;
            let now = runner.time.tick(runner.engine)?;
            if runner.acknowledge(&echo(&bytes), now)? == Acked::CompletedPendingRecovery {
                return Ok(());
            }
        }
    }
}

fn echo(bytes: &[u8; CHECKPOINT_SIZE]) -> [u8; ACK_SIZE] {
    let mut ack = [0; ACK_SIZE];
    ack[..4].copy_from_slice(ACK_MAGIC);
    ack[4..].copy_from_slice(bytes);
    ack
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::{Direction, Phase, payload};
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

    impl Engine for Fake {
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

    fn wire(runner: &mut Resumable<'_, Fake>) -> [u8; CHECKPOINT_SIZE] {
        let Progress::Checkpoint(bytes) = runner.step().unwrap() else {
            panic!("expected a foreground checkpoint");
        };
        bytes
    }

    #[test]
    fn resumable_dispatch_yields_each_checkpoint_and_ack_never_calls_engine() {
        use Call::*;
        let mut engine = Fake {
            clock_step: 1,
            ..Fake::default()
        };
        let mut session = session();
        let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
        for (i, expected) in [
            Some(Recheck),
            Some(Master),
            None,
            Some(ArmRx),
            None,
            Some(SubmitTx),
            Some(PollTx),
            Some(PollRx),
            None,
            Some(Stop),
        ]
        .iter()
        .enumerate()
        {
            let before = r.engine.calls.len();
            let bytes = wire(&mut r);
            assert_eq!([bytes[4], bytes[5]], [(i + 1) as u8; 2]);
            assert!(
                r.engine.calls[before..]
                    .iter()
                    .filter(|call| **call != Clock)
                    .eq(expected.iter())
            );
            let after = r.engine.calls.len();
            assert_eq!(
                r.acknowledge(&echo(&bytes), r.engine.ticks),
                Ok(if i == 9 {
                    Acked::CompletedPendingRecovery
                } else {
                    Acked::Continue
                }),
            );
            assert_eq!(r.engine.calls.len(), after);
        }
        let count = r.engine.calls.len();
        assert_eq!(r.step(), Err(Fault::Refused));
        assert_eq!(r.engine.calls.len(), count);
        drop(r);
        assert_eq!(session.phase(), Phase::CompletedPendingRecovery);
    }

    #[test]
    fn bypassing_any_foreground_checkpoint_latches_refusal_without_io() {
        for target in 1..=10 {
            for invalid in [false, true] {
                let mut engine = Fake::default();
                let mut session = session();
                let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
                for i in 1..=target {
                    let bytes = wire(&mut r);
                    if i == target {
                        let count = r.engine.calls.len();
                        if invalid {
                            let mut wrong = echo(&bytes);
                            wrong[4] ^= 1;
                            assert_eq!(r.acknowledge(&wrong, 0), Err(Fault::Refused));
                        } else {
                            assert_eq!(r.step(), Err(Fault::Refused));
                        }
                        assert_eq!(r.acknowledge(&echo(&bytes), 0), Err(Fault::Refused));
                        assert_eq!(r.step(), Err(Fault::Refused));
                        assert_eq!(r.engine.calls.len(), count);
                    } else {
                        r.acknowledge(&echo(&bytes), 0).unwrap();
                    }
                }
                drop(r);
                assert_eq!(session.phase(), Phase::StopUnverifiable);
            }
        }
    }

    #[test]
    fn replay_after_an_ack_burns_the_attempt_before_the_following_operation() {
        let mut engine = Fake::default();
        let mut session = session();
        let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
        let ack = echo(&wire(&mut r));
        r.acknowledge(&ack, 0).unwrap();
        assert_eq!(r.acknowledge(&ack, 0), Err(Fault::Refused));
        assert_eq!(r.step(), Err(Fault::Refused));
        assert!(!r.engine.calls.contains(&Call::Master));
    }

    #[test]
    fn parked_watchdog_and_cross_boundary_clock_regression_block_mastering() {
        for parked_timeout in [false, true] {
            let mut engine = Fake::default();
            let mut session = session();
            let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
            let ack = echo(&wire(&mut r));
            if parked_timeout {
                assert_eq!(r.check_time(MAX_ELAPSED_TICKS), Err(Fault::Deadline));
                assert_eq!(r.acknowledge(&ack, 1), Err(Fault::Refused));
            } else {
                r.acknowledge(&ack, 1).unwrap();
                // Engine time is still zero. The clock cannot go backward
                // across a resident/foreground boundary.
                assert_eq!(r.step(), Err(Fault::Deadline));
            }
            assert_eq!(r.step(), Err(Fault::Refused));
            assert!(!r.engine.calls.contains(&Call::Master));
        }
    }

    #[test]
    fn polling_makes_one_observation_and_returns_to_the_caller() {
        let mut engine = Fake {
            tx_pending: true,
            rx_pending: true,
            ..Fake::default()
        };
        let mut session = session();
        let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
        for _ in 1..=6 {
            let bytes = wire(&mut r);
            r.acknowledge(&echo(&bytes), 0).unwrap();
        }
        for operation in [Call::PollTx, Call::PollRx] {
            let before = r.engine.calls.len();
            assert_eq!(r.step(), Ok(Progress::PollAgain));
            assert_eq!(
                &r.engine.calls[before..],
                &[Call::Clock, operation, Call::Clock]
            );
            if r.engine.tx_pending {
                r.engine.tx_pending = false;
            } else {
                r.engine.rx_pending = false;
            }
            let bytes = wire(&mut r);
            r.acknowledge(&echo(&bytes), 0).unwrap();
        }
    }

    #[test]
    fn dropping_with_final_record_unacknowledged_never_reports_success() {
        let mut engine = Fake::default();
        let mut session = session();
        let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
        for _ in 1..10 {
            let bytes = wire(&mut r);
            r.acknowledge(&echo(&bytes), 0).unwrap();
        }
        assert_eq!(wire(&mut r)[4], 10);
        assert_eq!(r.session.phase(), Phase::AwaitingVerifiedStop);
        drop(r);
        assert_eq!(session.phase(), Phase::StopUnverifiable);
        let count = engine.calls.len();
        assert!(Resumable::start(&mut session, &mut engine, START).is_err());
        assert_eq!(engine.calls.len(), count);
    }
    #[test]
    fn independent_watchdog_expires_while_the_engine_clock_is_frozen_and_dos_is_away() {
        for pause_after in [1, 2, 6, 10] {
            let mut engine = Fake::default();
            let mut session = session();
            let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
            for _ in 1..pause_after {
                let bytes = wire(&mut r);
                r.acknowledge(&echo(&bytes), 0).unwrap();
            }
            let outstanding = echo(&wire(&mut r));
            let count = r.engine.calls.len();
            for tick in 0..MAX_ELAPSED_TICKS {
                assert_eq!(r.service_watchdog(0, Some(tick)), Ok(()));
            }
            assert_eq!(
                r.service_watchdog(0, Some(MAX_ELAPSED_TICKS)),
                Err(Fault::Deadline)
            );
            assert_eq!(r.engine.calls.len(), count);
            assert_eq!(r.acknowledge(&outstanding, 0), Err(Fault::Refused));
            assert_eq!(r.step(), Err(Fault::Refused));
            assert_eq!(r.engine.calls.len(), count);
            drop(r);
            assert_eq!(session.phase(), Phase::StopUnverifiable);
        }
    }

    #[test]
    fn watchdog_refuses_missing_frozen_or_regressed_samples_without_engine_io() {
        for (engine_now, independent_now) in [(5, None), (5, Some(7)), (5, Some(8)), (4, Some(9))] {
            let mut engine = Fake::default();
            let mut session = session();
            let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
            assert_eq!(r.service_watchdog(5, Some(8)), Ok(()));
            assert_eq!(
                r.service_watchdog(engine_now, independent_now),
                Err(Fault::Deadline)
            );
            assert_eq!(r.service_watchdog(5, Some(9)), Err(Fault::Refused));
            assert_eq!(r.step(), Err(Fault::Refused));
            assert!(r.engine.calls.is_empty());
        }
    }

    #[test]
    fn watch_samples_neither_refresh_the_deadline_nor_reopen_completion() {
        let mut engine = Fake {
            clock_step: 1,
            ..Fake::default()
        };
        let mut session = session();
        let mut r = Resumable::start(&mut session, &mut engine, START).unwrap();
        for i in 1..=10 {
            let bytes = wire(&mut r);
            assert_eq!(r.service_watchdog(r.engine.ticks, Some(i + 20)), Ok(()));
            r.acknowledge(&echo(&bytes), r.engine.ticks).unwrap();
        }
        let count = r.engine.calls.len();
        assert_eq!(r.service_watchdog(MAX_ELAPSED_TICKS, None), Ok(()));
        assert_eq!(r.session.phase(), Phase::CompletedPendingRecovery);
        assert_eq!(r.step(), Err(Fault::Refused));
        assert_eq!(r.engine.calls.len(), count);
    }
}
