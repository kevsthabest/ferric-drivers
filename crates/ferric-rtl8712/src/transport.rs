//! Synchronous contract proposed for a future Ferric USB provider adapter.
//! Host tests use a mock; this is not an ABI or a hardware implementation.

use core::num::NonZeroU32;

use crate::{
    tx,
    usb::{Endpoint, Profile},
};

pub const MAX_BULK: usize = crate::firmware::RECORD_PAYLOAD + crate::firmware::RECORD_HEADER;
pub const TIMEOUT_MS: u16 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub handle: NonZeroU32,
    pub generation: NonZeroU32,
    /// Maximum length that can be sent in one bulk OUT request.
    /// Splitting a Realtek record across multiple USB requests is not supported.
    pub max_bulk_out: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    ProfileMismatch,
    Unavailable,
    Busy,
    Closed,
    Stale,
    InvalidEndpoint,
    InvalidLength,
    Short,
    Timeout,
    Stall,
    Fault,
    NotQuiescent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxError {
    Framing(tx::Error),
    Transport(Error),
}

/// The provider must validate the entire lease on each call and serialize
/// device generation changes against operations. An error from claim must
/// leave no lease behind. Buffers are not borrowed past a method's return:
/// use provider-owned storage for anything the controller may still access.
pub trait Provider {
    fn claim(&mut self, captured: &Profile) -> Result<Lease, Error>;
    fn control(
        &mut self,
        lease: Lease,
        setup: [u8; 8],
        data: &mut [u8],
        timeout_ms: u16,
    ) -> Result<usize, Error>;
    fn bulk_read(
        &mut self,
        lease: Lease,
        endpoint: Endpoint,
        data: &mut [u8],
        timeout_ms: u16,
    ) -> Result<usize, Error>;
    fn bulk_write(
        &mut self,
        lease: Lease,
        endpoint: Endpoint,
        data: &[u8],
        timeout_ms: u16,
    ) -> Result<usize, Error>;
    /// Cancel work and prove the old generation can no longer touch buffers,
    /// even if a different device has since appeared at the same USB address.
    fn cancel_and_drain(&mut self, lease: Lease, timeout_ms: u16) -> Result<(), Error>;
    /// On error, the exact lease remains recorded by the provider.
    fn release(&mut self, lease: Lease) -> Result<(), Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active,
    Retained,
    Released,
}

#[must_use = "explicitly stop the session; dropping it does not release the provider lease"]
pub struct Session<'a, P: Provider> {
    provider: &'a mut P,
    profile: Profile,
    lease: Lease,
    state: State,
}

impl<'a, P: Provider> Session<'a, P> {
    pub fn open(provider: &'a mut P, observed: Profile, expected: &Profile) -> Result<Self, Error> {
        observed
            .match_capture(expected)
            .map_err(|_| Error::ProfileMismatch)?;
        let lease = provider.claim(&observed)?;
        Ok(Self {
            provider,
            profile: observed,
            lease,
            state: State::Active,
        })
    }

    fn active(&self) -> Result<(), Error> {
        match self.state {
            State::Active => Ok(()),
            State::Retained => Err(Error::NotQuiescent),
            State::Released => Err(Error::Closed),
        }
    }

    fn endpoint(&self, address: u8, input: bool) -> Result<Endpoint, Error> {
        self.profile
            .config
            .endpoints()
            .iter()
            .copied()
            .find(|e| e.address == address && e.is_in() == input)
            .ok_or(Error::InvalidEndpoint)
    }

    fn complete(
        &mut self,
        result: Result<usize, Error>,
        requested: usize,
        allow_short: bool,
    ) -> Result<usize, Error> {
        match result {
            Ok(n) if n <= requested && (allow_short || n == requested) => Ok(n),
            Ok(n) if n < requested => {
                self.state = State::Retained;
                Err(Error::Short)
            }
            Ok(_) => {
                self.state = State::Retained;
                Err(Error::Fault)
            }
            Err(e) => {
                self.state = State::Retained;
                Err(e)
            }
        }
    }

    pub fn vendor_control_exact(&mut self, setup: [u8; 8], data: &mut [u8]) -> Result<(), Error> {
        self.active()?;
        // Device-recipient vendor requests only. No SET_CONFIGURATION,
        // interface switching, or generic USB standard/class commands here.
        if !matches!(setup[0], 0x40 | 0xc0) {
            return Err(Error::InvalidEndpoint);
        }
        if data.len() > MAX_BULK
            || usize::from(u16::from_le_bytes([setup[6], setup[7]])) != data.len()
        {
            return Err(Error::InvalidLength);
        }
        let result = self.provider.control(self.lease, setup, data, TIMEOUT_MS);
        self.complete(result, data.len(), false).map(|_| ())
    }

    pub fn bulk_read(&mut self, address: u8, data: &mut [u8]) -> Result<usize, Error> {
        self.active()?;
        let ep = self.endpoint(address, true)?;
        if data.is_empty() || data.len() > MAX_BULK {
            return Err(Error::InvalidLength);
        }
        let result = self.provider.bulk_read(self.lease, ep, data, TIMEOUT_MS);
        self.complete(result, data.len(), true)
    }

    /// Call before attempting firmware startup, so an incapable provider
    /// refuses before any vendor control requests or firmware records.
    pub fn check_firmware_out_capacity(&self) -> Result<(), Error> {
        self.active()?;
        if self.lease.max_bulk_out < MAX_BULK {
            return Err(Error::InvalidLength);
        }
        Ok(())
    }

    pub fn bulk_write_exact(&mut self, address: u8, data: &[u8]) -> Result<(), Error> {
        self.active()?;
        let ep = self.endpoint(address, false)?;
        if data.is_empty() || data.len() > MAX_BULK.min(self.lease.max_bulk_out) {
            return Err(Error::InvalidLength);
        }
        let result = self.provider.bulk_write(self.lease, ep, data, TIMEOUT_MS);
        self.complete(result, data.len(), false).map(|_| ())
    }

    /// Send one baseline MPDU as one bulk OUT request, using scratch that
    /// never becomes controller-owned. The provider must copy it into its
    /// own storage and prove retirement before reusing its storage.
    /// Success means complete USB delivery, not an 802.11 acknowledgement.
    pub fn transmit_legacy(
        &mut self,
        mpdu: &[u8],
        mac_id: u8,
        rate: tx::Rate,
        scratch: &mut [u8],
    ) -> Result<(), TxError> {
        self.active().map_err(TxError::Transport)?;
        let route = tx::BestEffortOut::from_profile(&self.profile).map_err(TxError::Framing)?;
        let required = tx::record_len(mpdu.len()).map_err(TxError::Framing)?;
        if required > MAX_BULK.min(self.lease.max_bulk_out) {
            return Err(TxError::Transport(Error::InvalidLength));
        }
        let n = tx::encode(scratch, mpdu, route, mac_id, rate).map_err(TxError::Framing)?;
        self.bulk_write_exact(route.endpoint().address, &scratch[..n])
            .map_err(TxError::Transport)
    }

    pub fn stop(&mut self) -> Result<(), Error> {
        if self.state == State::Released {
            return Ok(());
        }
        self.state = State::Retained;
        self.provider.cancel_and_drain(self.lease, TIMEOUT_MS)?;
        self.provider.release(self.lease)?;
        self.state = State::Released;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::tests::profile;

    struct Mock {
        claims: usize,
        transfers: usize,
        drains: usize,
        releases: usize,
        generation: u32,
        max_bulk_out: usize,
        claim: Result<(), Error>,
        drain: Result<(), Error>,
        release: Result<(), Error>,
        result: Result<usize, Error>,
    }

    impl Mock {
        fn new() -> Self {
            Self {
                claims: 0,
                transfers: 0,
                drains: 0,
                releases: 0,
                generation: 1,
                max_bulk_out: MAX_BULK,
                claim: Ok(()),
                drain: Ok(()),
                release: Ok(()),
                result: Ok(2),
            }
        }

        fn io(&mut self, lease: Lease, ms: u16) -> Result<usize, Error> {
            assert_eq!(ms, TIMEOUT_MS);
            if lease.generation.get() != self.generation {
                return Err(Error::Stale);
            }
            self.transfers += 1;
            self.result
        }
    }

    impl Provider for Mock {
        fn claim(&mut self, _: &Profile) -> Result<Lease, Error> {
            self.claims += 1;
            self.claim?;
            Ok(Lease {
                handle: NonZeroU32::new(1).unwrap(),
                generation: NonZeroU32::new(self.generation).unwrap(),
                max_bulk_out: self.max_bulk_out,
            })
        }
        fn control(&mut self, l: Lease, _: [u8; 8], _: &mut [u8], t: u16) -> Result<usize, Error> {
            self.io(l, t)
        }
        fn bulk_read(
            &mut self,
            l: Lease,
            _: Endpoint,
            _: &mut [u8],
            t: u16,
        ) -> Result<usize, Error> {
            self.io(l, t)
        }
        fn bulk_write(&mut self, l: Lease, _: Endpoint, _: &[u8], t: u16) -> Result<usize, Error> {
            self.io(l, t)
        }
        fn cancel_and_drain(&mut self, _: Lease, t: u16) -> Result<(), Error> {
            assert_eq!(t, TIMEOUT_MS);
            self.drains += 1;
            self.drain
        }
        fn release(&mut self, _: Lease) -> Result<(), Error> {
            assert!(self.drains > 0 && self.drain.is_ok());
            self.releases += 1;
            self.release
        }
    }

    #[test]
    fn never_claim_mismatched_device_or_transfer_after_claim_refusal() {
        let mut m = Mock::new();
        let mut bad = profile();
        bad.device.release_bcd += 1;
        assert!(matches!(
            Session::open(&mut m, bad, &profile()),
            Err(Error::ProfileMismatch)
        ));
        assert_eq!(m.claims, 0);
        for error in [Error::Unavailable, Error::Busy] {
            m.claim = Err(error);
            assert!(matches!(Session::open(&mut m, profile(), &profile()), Err(e) if e == error));
        }
        assert_eq!(m.transfers, 0);
    }

    #[test]
    fn only_valid_endpoint_direction_and_vendor_request_reach_provider() {
        let mut m = Mock::new();
        let mut s = Session::open(&mut m, profile(), &profile()).unwrap();
        assert_eq!(
            s.bulk_write_exact(0x83, &[0; 2]),
            Err(Error::InvalidEndpoint)
        );
        assert_eq!(s.bulk_read(4, &mut [0; 2]), Err(Error::InvalidEndpoint));
        assert_eq!(
            s.bulk_write_exact(4, &[0; MAX_BULK + 1]),
            Err(Error::InvalidLength)
        );
        assert_eq!(
            s.vendor_control_exact([0; 8], &mut []),
            Err(Error::InvalidEndpoint)
        );
        assert_eq!(
            s.vendor_control_exact([0xc0, 5, 0, 0, 0, 0, 2, 0], &mut []),
            Err(Error::InvalidLength)
        );
        assert_eq!(s.provider.transfers, 0);
        assert_eq!(s.bulk_read(0x83, &mut [0; 3]), Ok(2));
        assert_eq!(s.bulk_write_exact(4, &[0; 2]), Ok(()));
        assert_eq!(
            s.vendor_control_exact([0xc0, 5, 0, 0, 0, 0, 2, 0], &mut [0; 2]),
            Ok(())
        );
        assert_eq!(s.stop(), Ok(()));
        assert_eq!(s.stop(), Ok(()));
        assert_eq!(s.provider.releases, 1);
        assert_eq!(s.bulk_read(0x83, &mut [0; 2]), Err(Error::Closed));
    }

    #[test]
    fn small_transport_refuses_firmware_without_sending_a_partial_record() {
        let mut m = Mock::new();
        m.max_bulk_out = 4096;
        let mut s = Session::open(&mut m, profile(), &profile()).unwrap();
        assert_eq!(s.check_firmware_out_capacity(), Err(Error::InvalidLength));
        assert_eq!(s.bulk_write_exact(4, &[0; 4097]), Err(Error::InvalidLength));
        assert_eq!(s.provider.transfers, 0);
        assert_eq!(s.stop(), Ok(()));
        let mut m = Mock::new();
        let mut s = Session::open(&mut m, profile(), &profile()).unwrap();
        assert_eq!(s.check_firmware_out_capacity(), Ok(()));
        assert_eq!(s.stop(), Ok(()));
    }

    #[test]
    fn bad_completion_blocks_io_until_proven_stop() {
        for (result, error) in [
            (Ok(1), Error::Short),
            (Ok(3), Error::Fault),
            (Err(Error::Timeout), Error::Timeout),
            (Err(Error::Stall), Error::Stall),
        ] {
            let mut m = Mock::new();
            m.result = result;
            let mut s = Session::open(&mut m, profile(), &profile()).unwrap();
            assert_eq!(s.bulk_write_exact(4, &[0; 2]), Err(error));
            assert_eq!(s.bulk_write_exact(4, &[0; 2]), Err(Error::NotQuiescent));
            s.provider.drain = Err(Error::NotQuiescent);
            assert_eq!(s.stop(), Err(Error::NotQuiescent));
            assert_eq!(s.provider.releases, 0);
            s.provider.drain = Ok(());
            assert_eq!(s.stop(), Ok(()));
            assert_eq!(s.provider.releases, 1);
        }
    }

    #[test]
    fn stale_attachment_and_failed_release_do_not_resume_io() {
        let mut m = Mock::new();
        let mut s = Session::open(&mut m, profile(), &profile()).unwrap();
        s.provider.generation = 2;
        assert_eq!(s.bulk_read(0x83, &mut [0; 2]), Err(Error::Stale));
        assert_eq!(s.provider.transfers, 0);
        s.provider.release = Err(Error::Busy);
        assert_eq!(s.stop(), Err(Error::Busy));
        assert_eq!(s.bulk_read(0x83, &mut [0; 2]), Err(Error::NotQuiescent));
        s.provider.release = Ok(());
        assert_eq!(s.stop(), Ok(()));
        assert_eq!(s.provider.drains, 2);
    }
}
