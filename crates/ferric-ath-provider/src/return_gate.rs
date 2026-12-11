//! Receive-only scheduling hint for the opt-in foreground recovery review.
//! Beacons are not authenticated. They never confer link or key admission.
const MAX_BEACON_GAP: u32 = 12;
const REQUIRED_RETURN: u8 = 3;
const ORIGINAL_GRACE: u32 = 36; // about 2 s of normal BIOS service ticks
#[derive(Clone,Copy)]
struct Candidate { ap:[u8;6], tick:u32, seq:u16, count:u8 }

pub(crate) struct ReturnGate {
    tick: u32,
    last: Option<(u32,u16)>,
    baseline: bool,
    saw_quiet: bool,
    returning: u8,
    quiet_since: u32,
    alternate: Option<Candidate>,
    ssid: [u8;32],
    ssid_len: u8,
}

impl ReturnGate {
    pub(crate) const fn new(ssid: [u8;32], ssid_len:u8) -> Self {
        Self { tick:0, last:None, baseline:false, saw_quiet:false, returning:0, quiet_since:0, alternate:None, ssid, ssid_len }
    }
    pub(crate) fn tick(&mut self, pending:bool) {
        self.tick = self.tick.wrapping_add(1);
        if !pending {
            self.saw_quiet = false;
            self.returning = 0;
            self.alternate = None;
            return;
        }
        if self.baseline && self.last.is_some_and(|(n,_)| {
            let age=self.tick.wrapping_sub(n);
            age > MAX_BEACON_GAP && (self.saw_quiet || age <= 90)
        }) {
            // This runs before the driver drains RX on the service tick.
            // No baseline, continuous beacons, and idle do not establish a return.
            if !self.saw_quiet { self.quiet_since = self.tick; }
            self.saw_quiet = true;
            self.returning = 0;
            self.last = None; // AP sequence can reset across the observed gap.
        }
    }

    pub(crate) fn observe(&mut self, raw:&[u8], ap:[u8;6], channel:u8, pending:bool) {
        let Some(frame) = raw.get(..raw.len().saturating_sub(4)) else { return; };
        let ssid = &self.ssid[..usize::from(self.ssid_len).min(self.ssid.len())];
        if let Some((peer,seq))=ferric_ath5k::scan::recovery_network_beacon(frame,channel,ssid) {
            if peer==ap {self.note(seq,pending);}
            else {self.note_alternate(peer,seq,pending);}
        }
    }

    fn note_alternate(&mut self, ap:[u8;6], seq:u16, pending:bool) {
        if !pending || !self.saw_quiet { return; }
        if let Some(mut a)=self.alternate {
            let gap=self.tick.wrapping_sub(a.tick);
            if gap<=MAX_BEACON_GAP {
                let forward=seq.wrapping_sub(a.seq)&0x0fff;
                if a.ap!=ap || gap==0 || forward==0 || forward>=0x800 { return; }
                a.tick=self.tick;
                a.seq=seq;
                a.count=a.count.saturating_add(1).min(REQUIRED_RETURN);
                self.alternate=Some(a);
                return;
            }
        }
        self.alternate=Some(Candidate{ap,tick:self.tick,seq,count:1});
    }

    pub(crate) fn can_sweep(&self,pending:bool)->bool{
        // Caller has already waited on the original channel; do not act
        // until the resident independently saw the peer's beacon gap.
        pending && self.baseline && self.saw_quiet
            && self.tick.wrapping_sub(self.quiet_since)>=ORIGINAL_GRACE
    }

    pub(crate) fn target(&self, old:[u8;6], pending:bool)->Option<[u8;6]>{
        if self.ready(pending){return Some(old);}
        if !pending || !self.saw_quiet || self.tick.wrapping_sub(self.quiet_since)<ORIGINAL_GRACE {
            return None;
        }
        self.alternate.filter(|a|a.count==REQUIRED_RETURN
            &&self.tick.wrapping_sub(a.tick)<=MAX_BEACON_GAP).map(|a|a.ap)
    }

    pub(crate) fn matches_network(&self, ssid:&[u8;32], len:u8)->bool{
        let n=usize::from(len);
        n>0 && n<=32 && len==self.ssid_len && self.ssid[..n]==ssid[..n]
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
    #[test]
    fn alternate_needs_quiet_grace_and_fresh_distinct_ticks(){
        let old=[2,1,1,1,1,1];
        let new=[2,2,2,2,2,2];
        let mut g=clean();
        g.note_alternate(new,1,false);
        assert!(g.alternate.is_none());
        wait(&mut g,MAX_BEACON_GAP+1,true);
        for seq in 1..=9{
            g.note_alternate(new,seq,true);
            assert_eq!(g.target(old,true),None);
            wait(&mut g,4,true);
        }
        assert_eq!(g.target(old,true),Some(new));
        assert!(g.can_sweep(true));
        assert!(!g.can_sweep(false));
        g.note(20,true);
        g.tick(true);
        g.note(21,true);
        g.tick(true);
        g.note(22,true);
        assert_eq!(g.target(old,true),Some(old));
        g.tick(false);
        assert_eq!(g.target(old,false),None);
        assert!(g.alternate.is_none());
    }

    #[test]
    fn alternate_cannot_mix_two_peers_or_reuse_duplicate_sequence(){
        let old=[2,1,1,1,1,1];
        let new=[2,2,2,2,2,2];
        let other=[2,3,3,3,3,3];
        let mut g=clean();
        wait(&mut g,MAX_BEACON_GAP+ORIGINAL_GRACE+1,true);
        g.note_alternate(new,1,true);
        g.note_alternate(new,2,true);
        g.tick(true);
        g.note_alternate(new,1,true);
        g.tick(true);
        g.note_alternate(other,3,true);
        assert_eq!(g.target(old,true),None);
        g.note_alternate(new,2,true);
        assert_eq!(g.target(old,true),None);
        g.tick(true);
        g.note_alternate(new,3,true);
        assert_eq!(g.target(old,true),Some(new));
        wait(&mut g,MAX_BEACON_GAP+1,true);
        assert_eq!(g.target(old,true),None);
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
