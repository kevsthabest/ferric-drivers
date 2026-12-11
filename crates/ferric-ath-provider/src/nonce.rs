//! Derive a fresh SNonce for every attempt from a private 256-bit seed.
//! Generate a new seed for every driver load (including a cold boot).
//! The same seed file can be used for multiple attempts in that load.
pub struct Guard {
    counter: u64,
}

impl Guard {
    pub const fn new() -> Self {
        Self { counter: 0 }
    }

    #[cfg(feature="foreground-recovery-review")]
    pub(crate) fn generation(&self) -> u64 { self.counter }

    pub fn issue(&mut self, seed: &[u8;32], sta: &[u8;6], ap: &[u8;6]) -> Option<[u8;32]> {
        if seed.iter().all(|b| *b == seed[0]) {
            return None;
        }
        self.counter = self.counter.checked_add(1)?;
        Some(ferric_ath5k::connection::snonce_for_attempt(seed, sta, ap, self.counter))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_seed_and_interleaved_ap_never_repeat_an_attempt_nonce() {
        let mut g = Guard::new();
        let mut seed = [0;32];
        seed[0] = 1;
        assert_eq!(g.issue(&[0;32], &[2;6], &[4;6]), None);
        assert_eq!(g.issue(&[7;32], &[2;6], &[4;6]), None);
        let a = g.issue(&seed, &[2;6], &[4;6]).unwrap();
        let b = g.issue(&seed, &[2;6], &[6;6]).unwrap();
        let c = g.issue(&seed, &[2;6], &[4;6]).unwrap();
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
    }

    #[test]
    fn counter_never_wraps() {
        let mut g = Guard { counter: u64::MAX };
        let mut seed = [0;32];
        seed[0] = 1;
        assert_eq!(g.issue(&seed, &[2;6], &[4;6]), None);
        assert_eq!(g.counter, u64::MAX);
    }
}
