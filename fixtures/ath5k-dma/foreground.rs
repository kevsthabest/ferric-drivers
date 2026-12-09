//! Pure one-slot rendezvous for a future resident and trusted foreground DOS client.
//! This code performs no DOS, device or memory-mapping operations.

use super::transfer::{CHECKPOINT_SIZE, Checkpoint, Fault, Stage};
use super::{Id, MAX_ELAPSED_TICKS, MapDigest};

pub const ACK_SIZE: usize = 4 + CHECKPOINT_SIZE;
pub(super) const ACK_MAGIC: &[u8; 4] = b"FDA1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Acked {
    Continue,
    CompletedPendingRecovery,
}

pub struct Mailbox {
    boot: Id,
    run: Id,
    map: MapDigest,
    next: u8,
    last_tick: u32,
    pending: Option<[u8; CHECKPOINT_SIZE]>,
    stopped: bool,
}

impl Mailbox {
    pub fn new(boot: Id, run: Id, map: MapDigest) -> Result<Self, Fault> {
        if boot == [0; 16] || run == [0; 16] || map == [0; 32] {
            return Err(Fault::Refused);
        }
        Ok(Self {
            boot,
            run,
            map,
            next: 1,
            last_tick: 0,
            pending: None,
            stopped: false,
        })
    }

    /// Loss or ambiguity invalidates the pending record. No restart path.
    pub fn abort(&mut self) {
        self.pending = None;
        self.stopped = true;
    }

    fn live_tick(&mut self, now: u32) -> Result<(), Fault> {
        if self.stopped || self.next > Stage::StopObservedPendingRecovery as u8 {
            return Err(Fault::Refused);
        }
        if now < self.last_tick || now >= MAX_ELAPSED_TICKS {
            self.abort();
            return Err(Fault::Deadline);
        }
        self.last_tick = now;
        Ok(())
    }

    /// Resident hands one immutable record to the foreground caller and
    /// returns, with the transfer parked. The trusted resident supplies time.
    pub fn offer(&mut self, record: Checkpoint, now: u32) -> Result<[u8; CHECKPOINT_SIZE], Fault> {
        self.live_tick(now)?;
        if self.pending.is_some()
            || record.stage as u8 != self.next
            || (record.boot, record.run, record.map) != (self.boot, self.run, self.map)
            || record.elapsed_ticks != now
        {
            self.abort();
            return Err(Fault::Refused);
        }
        let wire = record.encode();
        self.pending = Some(wire);
        Ok(wire)
    }

    /// Only the trusted foreground client may acknowledge after a successful
    /// commit and, for the last record, close. The echo binds the acknowledgement
    /// to the exact bytes, but is not authentication or proof of a DOS flush.
    pub fn acknowledge(&mut self, ack: &[u8], now: u32) -> Result<Acked, Fault> {
        self.live_tick(now)?;
        let Some(expected) = self.pending.take() else {
            self.abort();
            return Err(Fault::Refused);
        };
        if ack.len() != ACK_SIZE || &ack[..4] != ACK_MAGIC || ack[4..] != expected {
            self.abort();
            return Err(Fault::Refused);
        }
        let last = self.next == Stage::StopObservedPendingRecovery as u8;
        self.next += 1;
        Ok(if last {
            Acked::CompletedPendingRecovery
        } else {
            Acked::Continue
        })
    }

    /// Call when the resident next runs or its watchdog fires, using its
    /// own monotonic clock. This model has no timer or cleanup authority.
    pub fn check_time(&mut self, now: u32) -> Result<(), Fault> {
        self.live_tick(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT: Id = [1; 16];
    const RUN: Id = [2; 16];
    const MAP: MapDigest = [3; 32];
    const STAGES: [Stage; 10] = [
        Stage::Authorized,
        Stage::MasteringVerified,
        Stage::BeforeArmRx,
        Stage::RxArmed,
        Stage::BeforeTx,
        Stage::TxSubmitted,
        Stage::TxCompleted,
        Stage::RxCompleted,
        Stage::BeforeStop,
        Stage::StopObservedPendingRecovery,
    ];

    fn make() -> Mailbox {
        Mailbox::new(BOOT, RUN, MAP).unwrap()
    }
    fn checkpoint(stage: Stage, now: u32) -> Checkpoint {
        Checkpoint {
            stage,
            elapsed_ticks: now,
            boot: BOOT,
            run: RUN,
            map: MAP,
        }
    }

    fn ack(wire: [u8; CHECKPOINT_SIZE]) -> [u8; ACK_SIZE] {
        let mut result = [0; ACK_SIZE];
        result[..4].copy_from_slice(ACK_MAGIC);
        result[4..].copy_from_slice(&wire);
        result
    }

    #[test]
    fn only_ten_committed_records_finish_and_success_never_reopens() {
        let mut box_ = make();
        for (i, stage) in STAGES.into_iter().enumerate() {
            let tick = (2 * i) as u32;
            let wire = box_.offer(checkpoint(stage, tick), tick).unwrap();
            assert_eq!(wire[4] as usize, i + 1);
            assert_eq!(
                box_.acknowledge(&ack(wire), tick + 1),
                Ok(if i == 9 {
                    Acked::CompletedPendingRecovery
                } else {
                    Acked::Continue
                })
            );
        }
        assert_eq!(
            box_.offer(checkpoint(Stage::Authorized, 20), 20),
            Err(Fault::Refused)
        );
    }

    #[test]
    fn every_changed_ack_byte_latches_refusal() {
        for index in 0..ACK_SIZE {
            let mut box_ = make();
            let wire = box_.offer(checkpoint(Stage::Authorized, 1), 1).unwrap();
            let mut damaged = ack(wire);
            damaged[index] ^= 1;
            assert_eq!(box_.acknowledge(&damaged, 2), Err(Fault::Refused));
            assert_eq!(box_.acknowledge(&ack(wire), 2), Err(Fault::Refused));
            assert_eq!(
                box_.offer(checkpoint(Stage::Authorized, 2), 2),
                Err(Fault::Refused)
            );
        }
    }

    #[test]
    fn no_overwrite_of_pending_record_or_ack_without_pending() {
        let mut box_ = make();
        let a = checkpoint(Stage::Authorized, 1);
        assert_eq!(box_.acknowledge(&ack(a.encode()), 1), Err(Fault::Refused));
        assert_eq!(box_.offer(a, 1), Err(Fault::Refused));
        let mut box_ = make();
        let wire = box_.offer(a, 1).unwrap();
        assert_eq!(box_.offer(a, 1), Err(Fault::Refused));
        assert_eq!(box_.acknowledge(&ack(wire), 2), Err(Fault::Refused));
    }

    #[test]
    fn stale_ack_for_pending_next_record_is_not_idempotent() {
        let mut box_ = make();
        let first = box_.offer(checkpoint(Stage::Authorized, 1), 1).unwrap();
        box_.acknowledge(&ack(first), 2).unwrap();
        let next = box_
            .offer(checkpoint(Stage::MasteringVerified, 3), 3)
            .unwrap();
        assert_eq!(box_.acknowledge(&ack(first), 4), Err(Fault::Refused));
        assert_eq!(box_.acknowledge(&ack(next), 4), Err(Fault::Refused));
    }

    #[test]
    fn wrong_stage_identity_or_timestamp_cannot_be_offered() {
        let good = checkpoint(Stage::Authorized, 1);
        for bad in [
            Checkpoint {
                stage: Stage::BeforeTx,
                ..good
            },
            Checkpoint { boot: RUN, ..good },
            Checkpoint { run: BOOT, ..good },
            Checkpoint {
                map: [4; 32],
                ..good
            },
            Checkpoint {
                elapsed_ticks: 0,
                ..good
            },
        ] {
            let mut box_ = make();
            assert_eq!(box_.offer(bad, 1), Err(Fault::Refused));
            assert_eq!(box_.offer(good, 1), Err(Fault::Refused));
        }
    }

    #[test]
    fn timeout_regression_abort_and_short_ack_fail_closed() {
        for now in [1, MAX_ELAPSED_TICKS] {
            let mut box_ = make();
            let wire = box_.offer(checkpoint(Stage::Authorized, 2), 2).unwrap();
            assert_eq!(box_.acknowledge(&ack(wire), now), Err(Fault::Deadline));
            assert_eq!(box_.acknowledge(&ack(wire), 2), Err(Fault::Refused));
        }
        let mut box_ = make();
        let wire = box_.offer(checkpoint(Stage::Authorized, 2), 2).unwrap();
        assert_eq!(box_.check_time(MAX_ELAPSED_TICKS), Err(Fault::Deadline));
        assert_eq!(box_.acknowledge(&ack(wire), 2), Err(Fault::Refused));
        let mut box_ = make();
        let wire = box_.offer(checkpoint(Stage::Authorized, 2), 2).unwrap();
        assert_eq!(
            box_.acknowledge(&ack(wire)[..ACK_SIZE - 1], 2),
            Err(Fault::Refused)
        );
        let mut box_ = make();
        let wire = box_.offer(checkpoint(Stage::Authorized, 2), 2).unwrap();
        box_.abort();
        assert_eq!(box_.acknowledge(&ack(wire), 2), Err(Fault::Refused));
    }
}
