#![no_std]

//! Pure state and fixed payloads for the standalone ATH5K transfer fixture.
//! Deliberately not linked by the driver build. The future resident owns
//! locks, checkpoints and hardware; this module cannot enable or stop DMA.

pub mod admission;
pub mod buffers;
pub mod transfer;
pub mod foreground;
pub mod transfer_log;
#[cfg(any(test, all(target_arch = "x86", target_os = "none", feature = "jemm-fixture")))]
mod pte;
#[cfg(any(test, all(target_arch = "x86", target_os = "none", feature = "jemm-fixture")))]
pub mod rehearsal;

#[cfg(all(target_arch = "x86", target_os = "none", feature = "jemm-fixture"))]
pub mod jemm_page;

pub const PAYLOAD_LEN: usize = 64;
pub const MAX_ELAPSED_TICKS: u32 = 180;
pub type Id = [u8; 16];
pub type MapDigest = [u8; 32];

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Direction {
    DosToPeer = 1,
    PeerToDos = 2,
}

pub fn payload(run_id: Id, direction: Direction) -> [u8; PAYLOAD_LEN] {
    let mut bytes = [0; PAYLOAD_LEN];
    bytes[..4].copy_from_slice(b"FDMA");
    bytes[4] = 1;
    bytes[5] = direction as u8;
    bytes[6..22].copy_from_slice(&run_id);
    for i in 22..PAYLOAD_LEN {
        bytes[i] = run_id[(i - 22) % 16] ^ (i as u8).wrapping_mul(29) ^ bytes[5];
    }
    bytes
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Phase {
    Prepared,
    MasteringAttempted,
    AwaitingTxCompletion,
    AwaitingRxCompletion,
    AwaitingVerifiedStop,
    CompletedPendingRecovery,
    RefusedBeforeStart,
    StopUnverifiable,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Refused;

pub struct Session {
    boot: Id,
    run: Id,
    token: Option<Id>,
    map: MapDigest,
    phase: Phase,
    last_tick: u32,
}

impl Session {
    /// Only construct after the caller records preparation, with its engine
    /// unstarted and bus mastering verified off. None of that is attested here.
    pub fn prepared(boot: Id, run: Id, token: Id, map: MapDigest) -> Result<Self, Refused> {
        if boot == [0; 16] || run == [0; 16] || token == [0; 16] || token == run
            || map == [0; 32]
        {
            return Err(Refused);
        }
        Ok(Self { boot, run, token: Some(token), map, phase: Phase::Prepared, last_tick: 0 })
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// All refusals are terminal. This is a report transition, not permission
    /// to free memory or to access a target after loss of transport.
    pub fn abort(&mut self) {
        self.token = None;
        self.phase = match self.phase {
            Phase::Prepared | Phase::RefusedBeforeStart => Phase::RefusedBeforeStart,
            Phase::CompletedPendingRecovery => Phase::CompletedPendingRecovery,
            _ => Phase::StopUnverifiable,
        };
    }

    /// Burn the token and enter the retained state *before* the first
    /// mastering write. The adapter must durably record this transition first.
    pub fn start_attempt(&mut self, boot: Id, run: Id, token: Id, map: MapDigest)
        -> Result<(), Refused>
    {
        if self.phase != Phase::Prepared || self.boot != boot || self.run != run
            || self.token != Some(token) || self.map != map
        {
            self.abort();
            return Err(Refused);
        }
        self.token = None;
        self.phase = Phase::MasteringAttempted;
        Ok(())
    }

    fn advance(&mut self, from: Phase, to: Phase, elapsed: u32, valid: bool)
        -> Result<(), Refused>
    {
        if self.phase != from || elapsed < self.last_tick || elapsed >= MAX_ELAPSED_TICKS
            || !valid
        {
            self.abort();
            return Err(Refused);
        }
        self.phase = to;
        self.last_tick = elapsed;
        Ok(())
    }

    /// Authorize one fixed TX after verified master enable. A caller must
    /// separately enforce the elapsed cap while waiting, not just at callbacks.
    pub fn begin_tx(&mut self, elapsed: u32, mastering_readback: bool)
        -> Result<[u8; PAYLOAD_LEN], Refused>
    {
        self.advance(Phase::MasteringAttempted, Phase::AwaitingTxCompletion,
                     elapsed, mastering_readback)?;
        Ok(payload(self.run, Direction::DosToPeer))
    }

    pub fn tx_completed(&mut self, elapsed: u32, descriptor_advanced: bool, frames: u32)
        -> Result<(), Refused>
    {
        self.advance(Phase::AwaitingTxCompletion, Phase::AwaitingRxCompletion,
                     elapsed, descriptor_advanced && frames == 1)
    }

    pub fn rx_completed(&mut self, elapsed: u32, descriptor_advanced: bool, frames: u32,
                        bytes: &[u8]) -> Result<(), Refused>
    {
        self.advance(Phase::AwaitingRxCompletion, Phase::AwaitingVerifiedStop, elapsed,
                     descriptor_advanced && frames == 1
                     && bytes == payload(self.run, Direction::PeerToDos))
    }

    /// This is only the DOS half of a successful result. The host must also
    /// validate the independent peer receipt and durable checkpoint sequence.
    pub fn verified_stop(&mut self, elapsed: u32, engine_idle: bool, mastering_off: bool,
                         guards_intact: bool, map: MapDigest) -> Result<(), Refused>
    {
        self.advance(Phase::AwaitingVerifiedStop, Phase::CompletedPendingRecovery, elapsed,
                     engine_idle && mastering_off && guards_intact && self.map == map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOOT: Id = [1; 16];
    const RUN: Id = [2; 16];
    const TOKEN: Id = [3; 16];
    const MAP: MapDigest = [4; 32];

    fn prepared() -> Session {
        Session::prepared(BOOT, RUN, TOKEN, MAP).unwrap()
    }

    fn started() -> Session {
        let mut s = prepared();
        s.start_attempt(BOOT, RUN, TOKEN, MAP).unwrap();
        s
    }

    fn before_stop() -> Session {
        let mut s = started();
        assert_eq!(s.begin_tx(0, true).unwrap(), payload(RUN, Direction::DosToPeer));
        s.tx_completed(1, true, 1).unwrap();
        s.rx_completed(2, true, 1, &payload(RUN, Direction::PeerToDos)).unwrap();
        s
    }

    #[test]
    fn only_complete_path_remains_pending_recovery() {
        let mut s = before_stop();
        s.verified_stop(3, true, true, true, MAP).unwrap();
        assert_eq!(s.phase(), Phase::CompletedPendingRecovery);
        assert_eq!(s.start_attempt(BOOT, RUN, TOKEN, MAP), Err(Refused));
        assert_eq!(s.phase(), Phase::CompletedPendingRecovery);
    }

    #[test]
    fn changed_boot_run_token_or_map_refuses_before_start() {
        for args in [([9;16], RUN, TOKEN, MAP), (BOOT, [9;16], TOKEN, MAP),
                     (BOOT, RUN, [9;16], MAP), (BOOT, RUN, TOKEN, [9;32])] {
            let mut s = prepared();
            assert_eq!(s.start_attempt(args.0,args.1,args.2,args.3), Err(Refused));
            assert_eq!(s.start_attempt(BOOT,RUN,TOKEN,MAP), Err(Refused));
            assert_eq!(s.phase(), Phase::RefusedBeforeStart);
        }
    }

    #[test]
    fn master_failure_and_replay_never_restore() {
        let mut s = started();
        assert_eq!(s.begin_tx(1, false), Err(Refused));
        assert_eq!(s.phase(), Phase::StopUnverifiable);
        let mut s = started();
        assert_eq!(s.start_attempt(BOOT, RUN, TOKEN, MAP), Err(Refused));
        assert_eq!(s.phase(), Phase::StopUnverifiable);
    }

    #[test]
    fn transport_loss_after_start_rejects_late_results() {
        let mut s = before_stop();
        s.abort();
        assert_eq!(s.verified_stop(4, true, true, true, MAP), Err(Refused));
        assert_eq!(s.phase(), Phase::StopUnverifiable);
    }

    #[test]
    fn no_time_regression_or_deadline_extension() {
        for elapsed in [5, MAX_ELAPSED_TICKS, u32::MAX] {
            let mut s = started();
            s.begin_tx(6, true).unwrap();
            assert_eq!(s.tx_completed(elapsed, true, 1), Err(Refused));
            assert_eq!(s.phase(), Phase::StopUnverifiable);
        }
    }

    #[test]
    fn bad_descriptors_counts_and_rx_payload_fail() {
        for (desc, count) in [(false, 1), (true, 0), (true, 2)] {
            let mut s = started();
            s.begin_tx(0, true).unwrap();
            assert_eq!(s.tx_completed(1, desc, count), Err(Refused));
        }
        let mut s = started();
        s.begin_tx(0, true).unwrap();
        s.tx_completed(1, true, 1).unwrap();
        assert_eq!(s.rx_completed(2, true, 1, &payload(RUN, Direction::DosToPeer)), Err(Refused));
    }

    #[test]
    fn stop_requires_all_checks() {
        for (idle, off, guard, map) in [(false,true,true,MAP),(true,false,true,MAP),
                                        (true,true,false,MAP),(true,true,true,[0;32])] {
            let mut s = before_stop();
            assert_eq!(s.verified_stop(3, idle, off, guard, map), Err(Refused));
            assert_eq!(s.phase(), Phase::StopUnverifiable);
        }
    }

    #[test]
    fn wire_format_golden_vectors() {
        let id = [0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15];
        let tx = payload(id, Direction::DosToPeer);
        let rx = payload(id, Direction::PeerToDos);
        let golden = [127,155,187,215,247,11,43,79,111,139,171,183,215,251,27,63];
        assert_eq!(&tx[..22], b"FDMA\x01\x01\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f");
        assert_eq!(&tx[22..38], &golden);
        assert_eq!(rx[5], 2);
        for i in 22..PAYLOAD_LEN {
            assert_eq!(tx[i] ^ rx[i], 3);
        }
    }
}
