//! Receive-only scheduling hint for the opt-in foreground recovery review.
//! Beacons are not authenticated. They never confer link or key admission.
const MAX_BEACON_GAP: u32 = 12;
const REQUIRED_RETURN: u8 = 3;

pub(crate) struct ReturnGate {
    tick: u32,
    last: Option<(u32,u16)>,
    baseline: bool,
    saw_quiet: bool,
    returning: u8,
    ssid: [u8;32],
    ssid_len: u8,
}

impl ReturnGate {
    pub(crate) const fn new(ssid: [u8;32], ssid_len:u8) -> Self {
        Self { tick:0, last:None, baseline:false, saw_quiet:false, returning:0, ssid, ssid_len }
    }
    pub(crate) fn tick(&mut self, pending:bool) {
        self.tick = self.tick.wrapping_add(1);
        if !pending {
            self.saw_quiet = false;
            self.returning = 0;
            return;
        }
        if self.baseline && self.last.is_some_and(|(n,_)| {
            let age=self.tick.wrapping_sub(n);
            age > MAX_BEACON_GAP && (self.saw_quiet || age <= 90)
        }) {
            // This runs before the driver drains RX on the service tick.
            // No baseline, continuous beacons, and idle do not establish a return.
            self.saw_quiet = true;
            self.returning = 0;
            self.last = None; // AP sequence can reset across the observed gap.
        }
    }

    pub(crate) fn observe(&mut self, raw:&[u8], ap:[u8;6], channel:u8, pending:bool) {
        let Some(frame) = raw.get(..raw.len().saturating_sub(4)) else { return; };
        let ssid = &self.ssid[..usize::from(self.ssid_len).min(self.ssid.len())];
        if let Some(seq) = ferric_ath5k::scan::recovery_beacon_sequence(frame, &ap, channel, ssid) {
            self.note(seq,pending);
        }
    }

    fn note(&mut self, seq:u16, pending:bool) {
        if !pending {
            self.saw_quiet = false;
            self.returning = 0;
        }
        if let Some((prev_tick,prev_seq))=self.last {
            let gap=self.tick.wrapping_sub(prev_tick);
            // Same-tick queued frames and duplicate/reordered sequence do not
            // pad a streak, except that a genuinely long gap resets it.
            if gap <= MAX_BEACON_GAP {
                let forward=seq.wrapping_sub(prev_seq)&0x0fff;
                if gap == 0 || forward == 0 || forward >= 0x800 { return; }
                if !pending { self.baseline = true; }
            } else if !pending {
                self.baseline = false;
            } else {
                self.returning = 0;
            }
        }
        self.last = Some((self.tick,seq));
        if pending && self.saw_quiet {
            self.returning=self.returning.saturating_add(1).min(REQUIRED_RETURN);
        }
    }

    pub(crate) fn ready(&self, pending:bool) -> bool {
        pending && self.saw_quiet && self.returning == REQUIRED_RETURN
            && self.last.is_some_and(|(tick,_)| self.tick.wrapping_sub(tick) <= MAX_BEACON_GAP)
    }
    pub(crate) fn baseline(&self) -> bool {
        self.baseline && self.last.is_some_and(|(tick,_)| self.tick.wrapping_sub(tick) <= MAX_BEACON_GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn clean() -> ReturnGate {
        let mut g=ReturnGate::new([0;32],0);
        g.note(1,false);
        g.tick(false);
        g.note(2,false);
        assert!(g.baseline());
        g
    }
    fn wait(g:&mut ReturnGate,n:u32,pending:bool){for _ in 0..n {g.tick(pending);}}
    #[test]
    fn continuous_peer_beacons_cannot_open_gate() {
        let mut g=clean();
        for sequence in 3..28 {
            wait(&mut g,2,true);
            g.note(sequence,true);
            assert!(!g.ready(true));
        }
    }
    #[test]
    fn same_tick_and_duplicate_return_do_not_count_and_sequence_can_restart() {
        let mut g=clean();
        wait(&mut g,MAX_BEACON_GAP+1,true);
        g.note(4095,true);
        g.note(0,true);
        assert!(!g.ready(true));
        g.tick(true); g.note(4095,true); g.note(0,true);
        assert!(!g.ready(true));
        g.tick(true); g.note(1,true);
        assert!(g.ready(true));
        assert!(!g.ready(false));
        g.tick(false);
        assert!(!g.ready(true));
    }
    #[test]
    fn stale_return_or_missing_baseline_refuses() {
        let mut empty=ReturnGate::new([0;32],0);
        wait(&mut empty,MAX_BEACON_GAP+1,true);
        for s in 0..3 {empty.note(s,true);empty.tick(true);}
        assert!(!empty.ready(true));
        let mut g=clean();
        wait(&mut g,MAX_BEACON_GAP+1,true);
        for s in 0..3 {g.note(s,true);g.tick(true);}
        assert!(g.ready(true));
        wait(&mut g,MAX_BEACON_GAP+1,true);
        assert!(!g.ready(true));
    }
}
