//! One association's traffic-driven liveness observations.
//! Only arms evidence; never changes hardware, starts a handshake or calls DOS.
use ferric_ath5k::connection::AuthTx;

// Ticks from the existing periodic receive service, not a wall clock.
const MIN_GAP: u32 = 4;
const MAX_WINDOW: u32 = 55;
const MAX_RX_AGE: u32 = 90;
// Longer than the formation window, but bounded (~30 s at DOS BIOS rate).
// Starts exactly once when qualifying evidence forms; extra retries do not refresh it.
const HANDOFF_WINDOW: u32 = 540;
const TRIALS: u8 = 3;

pub(crate) struct Evidence {
    tick: u32, last_rx: Option<u32>, first: u32, previous: u32,
    failures: u8, pending_since: Option<u32>, stopped: bool,
}

impl Evidence {
    pub(crate) const fn new() -> Self {
        Self { tick: 0, last_rx: None, first: 0, previous: 0, failures: 0, pending_since: None, stopped: false }
    }
    pub(crate) fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        if self.last_rx.is_some_and(|n| self.tick.wrapping_sub(n) > MAX_RX_AGE) {
            self.last_rx = None;
        }
        if self.failures != 0 && self.tick.wrapping_sub(self.first) > MAX_WINDOW {
            self.failures = 0;
        }
        if self.pending_since.is_some_and(|tick| self.tick.wrapping_sub(tick) > HANDOFF_WINDOW) {
            self.pending_since = None;
            self.stopped = true;
        }
    }
    pub(crate) fn clean_receive(&mut self) { self.last_rx = Some(self.tick); }
    pub(crate) fn peer_data(&mut self) {
        self.failures = 0;
        self.pending_since = None;
    }

    pub(crate) fn tx(&mut self, status: AuthTx, raw: Option<u32>) {
        if self.stopped { return; }
        match status {
            AuthTx::DoneOk => self.peer_data(),
            // AR5212 status 0 low nibble: OK, excessive retries, FIFO
            // underrun, filtered. Require exact retry-only plus nonzero
            // short/long retry count, and a recent clean RX descriptor copy.
            AuthTx::DoneNotOk if raw.is_some_and(|w| w & 0xf == 2 && w & 0xff0 != 0) => {
                if self.pending_since.is_some() { return; }
                if self.last_rx.is_none() { self.failures = 0; return; }
                if self.failures == 0 {
                    self.first = self.tick;
                } else if self.tick.wrapping_sub(self.previous) < MIN_GAP {
                    return;
                }
                self.previous = self.tick;
                self.failures = self.failures.saturating_add(1).min(TRIALS);
                if self.failures == TRIALS { self.pending_since = Some(self.tick); }
            }
            _ => { self.peer_data(); self.stopped = true; }
        }
    }

    pub(crate) fn pending(&self) -> bool {
        !self.stopped && self.pending_since.is_some()
    }

    pub(crate) fn take(&mut self) -> bool {
        if !self.pending() { return false; }
        self.stopped = true;
        self.peer_data();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RETRY: Option<u32> = Some(0x5e14_0a02);
    fn advance(e: &mut Evidence, n: u32) { for _ in 0..n { e.tick(); } }
    fn streak(e: &mut Evidence) {
        for _ in 0..3 { e.tx(AuthTx::DoneNotOk, RETRY); advance(e, MIN_GAP); }
    }
    #[test]
    fn qualifying_rx_and_spaced_device_completions_earn_only_one_signal() {
        let mut e = Evidence::new();
        e.clean_receive();
        e.tx(AuthTx::DoneNotOk, RETRY);
        for _ in 0..10 { e.tx(AuthTx::DoneNotOk, RETRY); }
        assert!(!e.take());
        advance(&mut e, MIN_GAP);
        e.tx(AuthTx::DoneNotOk, RETRY);
        advance(&mut e, MIN_GAP);
        e.tx(AuthTx::DoneNotOk, RETRY);
        assert!(e.take());
        e.clean_receive();
        streak(&mut e);
        assert!(!e.take());
    }
    #[test]
    fn idle_no_rx_and_stale_rx_do_not_admit() {
        let mut e = Evidence::new();
        streak(&mut e);
        assert!(!e.take());
        e.clean_receive();
        advance(&mut e, MAX_RX_AGE + 1);
        streak(&mut e);
        assert!(!e.take());
        e.clean_receive();
        advance(&mut e, MAX_WINDOW);
        assert!(!e.take());
    }
    #[test]
    fn descriptor_failures_and_mixed_status_are_terminal() {
        for raw in [None, Some(0xffff_ffff), Some(0x0a06), Some(0x0a0a), Some(2)] {
            let mut e = Evidence::new();
            e.clean_receive();
            e.tx(AuthTx::DoneNotOk, raw);
            streak(&mut e);
            assert!(!e.take());
        }
        for status in [AuthTx::NoDone, AuthTx::BadStatus, AuthTx::NotSubmitted] {
            let mut e = Evidence::new();
            e.clean_receive();
            e.tx(status, None);
            streak(&mut e);
            assert!(!e.take());
        }
    }
    #[test]
    fn current_peer_progress_or_expiry_cancels_the_streak() {
        let mut e = Evidence::new();
        e.clean_receive();
        streak(&mut e);
        e.peer_data();
        assert!(!e.take());
        streak(&mut e);
        e.tx(AuthTx::DoneOk, None);
        assert!(!e.take());
        streak(&mut e);
        advance(&mut e, HANDOFF_WINDOW + 1);
        assert!(!e.take());
    }
    #[test]
    fn handoff_outlives_formation_but_is_not_refreshed_by_retries() {
        let mut e = Evidence::new();
        e.clean_receive();
        streak(&mut e);
        advance(&mut e, MAX_RX_AGE + MAX_WINDOW);
        assert!(e.pending());
        e.tx(AuthTx::DoneNotOk, RETRY);
        advance(&mut e, HANDOFF_WINDOW);
        assert!(!e.pending());
    }
    #[test]
    fn a_descriptor_fault_invalidates_a_pending_handoff() {
        let mut e = Evidence::new();
        e.clean_receive();
        streak(&mut e);
        assert!(e.pending());
        e.tx(AuthTx::BadStatus, None);
        assert!(!e.take());
    }
    #[test]
    fn wrap_is_safe_and_new_link_has_no_old_evidence() {
        let mut e = Evidence::new();
        e.tick = u32::MAX - 1;
        e.clean_receive();
        streak(&mut e);
        assert!(!Evidence::new().take());
        assert!(e.take());
    }
}
