//! Experimental opt-in foreground seam. No DOS entry point or loss detector.
//! None of the released build features turn this on.
use ferric_ath5k::connection::WifiConnectReq;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    /// No physical action ran; a caller may wait for foreground admission.
    NotAdmitted,
    AlreadyAttempted,
    ParkRefused,
    RejoinRefused,
    Recovered,
    #[cfg(feature="foreground-auto-review")]
    RecoveredAlternate,
    #[cfg(feature="foreground-auto-review")]
    AdmissionRefused(u8),
    #[cfg(feature="foreground-auto-review")]
    ScanRetained(u8),
    #[cfg(feature="foreground-auto-review")]
    ScanMiss(u16),
}

/// A one-shot permit owned by the foreground caller for one association.
/// The caller must discard it when that association ends or is replaced.
pub struct Attempt(bool);

impl Attempt {
    pub const fn armed() -> Self { Self(false) }
    pub fn cancel(&mut self) { self.0 = true; }
}

trait Hooks {
    fn admitted(&mut self) -> bool;
    fn park(&mut self) -> bool;
    fn rejoin(&mut self) -> bool;
}

fn run(attempt: &mut Attempt, hooks: &mut impl Hooks) -> Status {
    if attempt.0 { return Status::AlreadyAttempted; }
    if !hooks.admitted() { return Status::NotAdmitted; }
    attempt.cancel(); // Consume before the first mutation, including failures.
    if !hooks.park() { return Status::ParkRefused; }
    if !hooks.rejoin() { return Status::RejoinRefused; }
    Status::Recovered
}

fn matches_generation(generation: u64, request: &WifiConnectReq) -> bool {
    generation != 0 && request.reserved[..8] == generation.to_le_bytes()
}

struct ResidentHooks<'a> {
    request: &'a WifiConnectReq,
    entropy: &'a [u8; 32],
    replacement: Option<[u8;6]>,
    sweep: bool,
    detail: Option<crate::session::RejoinDetail>,
    refusal: u8,
    rejoin_status: u32,
}

impl Hooks for ResidentHooks<'_> {
    fn admitted(&mut self) -> bool {
        if crate::packet_api::ath_packet_callback_active() != 0
            || !crate::session::valid(self.request, self.entropy)
        { self.refusal=3; return false; }
        let s = crate::state();
        if !crate::verified_bench_endpoint(s) || s.linear == 0 || s.slot.is_none()
            || !s.dma.image_owned() || !matches!(s.pause, crate::session::Pause::None)
        { self.refusal=4; return false; }
        let (Some(link), Some(region)) = (s.link.as_mut(), s.dma.region()) else { self.refusal=4; return false; };
        if crate::arena::owned_region()!=Some(region) || link.ap!=self.request.bssid
            || link.channel!=self.request.channel || !matches_generation(link.recovery_generation,self.request)
        { self.refusal=5; return false; }
        #[cfg(feature="foreground-auto-review")]
        {
            if !link.return_gate.matches_network(&self.request.ssid,self.request.ssid_len){self.refusal=6; return false;}
            let scan_requested=self.request.reserved[8]==0xa9;
            if self.request.reserved[8]!=0&&!scan_requested{self.refusal=7; return false;}
            if let Some(target)=link.return_gate.target(link.ap,link.liveness.pending()){
                if target!=link.ap{self.replacement=Some(target);}
            }else if scan_requested&&link.return_gate.can_sweep(link.liveness.pending()){
                self.sweep=true;
            }else{self.refusal=8; return false;}
        }
        self.refusal=9; // Returned only if pending loss can no longer be consumed.
        link.liveness.take()
    }

    fn park(&mut self) -> bool {
        crate::ath_disconnect() == 0 && crate::ath_connect_policy() == 4
    }

    fn rejoin(&mut self) -> bool {
        // The existing rejoin validates the retained endpoint and arena again,
        // calls the resident nonce guard and performs a new WPA2 handshake.
        // Never bypass its terminal fault or recycle a failing attempt.
        self.rejoin_status=crate::ath_reconnect_to(self.request, *self.entropy, &mut self.detail,self.replacement,self.sweep);
        self.rejoin_status==0
    }
}

/// Internal foreground entry for a future separately-reviewed supervisor.
///
/// # Safety
/// Call only through the resident's serialized foreground dispatch, never
/// from a timer, IRQ, receive upcall, or a caller that can re-enter it. The
/// live Link owns its own one-use evidence; the caller must invalidate its
/// permit on manual disconnect/session replacement and provide fresh private
/// entropy and session-scoped credentials. The bounded descriptor signal
/// measures loss of link usability under ordinary traffic; it does not prove
/// RF cause, AP identity, or USB/DMA teardown safety. No DOS command or
/// interrupt other than the experimental foreground DDB verb calls this seam.
pub unsafe fn run_on_liveness_signal(
    attempt: &mut Attempt, request: &WifiConnectReq, entropy: &[u8; 32],
) -> Status {
    let mut hooks=ResidentHooks { request, entropy, replacement:None, sweep:false, detail:None, refusal:0, rejoin_status:0 };
    let result=run(attempt,&mut hooks);
    let _refusal=hooks.refusal;
    #[cfg(feature="foreground-auto-review")]
    {
        if result==Status::NotAdmitted{return Status::AdmissionRefused(_refusal);}
        if result==Status::Recovered&&(hooks.replacement.is_some()||hooks.sweep){return Status::RecoveredAlternate;}
        if result==Status::RejoinRefused&&hooks.sweep{
            if hooks.rejoin_status&0xff00_00ff==0xac00_0007{
                return Status::ScanMiss((hooks.rejoin_status>>8) as u16);
            }
            return Status::ScanRetained(match hooks.detail {
                Some(crate::session::RejoinDetail::ScanUnsafe)=>2,
                _=>3,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake { admit: bool, parked: bool, joined: bool, calls: Vec<char> }
    impl Hooks for Fake {
        fn admitted(&mut self) -> bool { self.calls.push('a'); self.admit }
        fn park(&mut self) -> bool { self.calls.push('p'); self.parked }
        fn rejoin(&mut self) -> bool { self.calls.push('j'); self.joined }
    }
    #[test]
    fn cookie_requires_the_exact_nonzero_association_generation() {
        let mut req = WifiConnectReq { ssid_len:0, pass_len:0, status:0, channel:0,
            bssid:[0;6], sta_mac:[0;6], ssid:[0;32], passphrase:[0;64], reserved:[0;48] };
        assert!(!matches_generation(0, &req));
        assert!(!matches_generation(1, &req));
        req.reserved[..8].copy_from_slice(&1u64.to_le_bytes());
        assert!(matches_generation(1, &req));
        assert!(!matches_generation(2, &req));
    }
    #[test]
    fn does_not_mutate_on_failed_admission() {
        let mut h = Fake::default();
        let mut a = Attempt::armed();
        assert_eq!(run(&mut a, &mut h), Status::NotAdmitted);
        assert_eq!(h.calls, ['a']);
    }
    #[test]
    fn refuse_park_never_rejoins_or_retries() {
        let mut h = Fake { admit: true, ..Fake::default() };
        let mut a = Attempt::armed();
        assert_eq!(run(&mut a, &mut h), Status::ParkRefused);
        assert_eq!(run(&mut a, &mut h), Status::AlreadyAttempted);
        assert_eq!(h.calls, ['a','p']);
    }
    #[test]
    fn requires_join_success_after_park() {
        for (joined, result) in [(false,Status::RejoinRefused),(true,Status::Recovered)] {
            let mut h = Fake { admit: true, parked: true, joined, ..Fake::default() };
            let mut a = Attempt::armed();
            assert_eq!(run(&mut a, &mut h), result);
            assert_eq!(run(&mut a, &mut h), Status::AlreadyAttempted);
            assert_eq!(h.calls, ['a','p','j']);
        }
    }
    #[test]
    fn operator_cancel_prevents_any_adapter_call() {
        let mut h = Fake::default();
        let mut a = Attempt::armed();
        a.cancel();
        assert_eq!(run(&mut a, &mut h), Status::AlreadyAttempted);
        assert!(h.calls.is_empty());
    }
}
