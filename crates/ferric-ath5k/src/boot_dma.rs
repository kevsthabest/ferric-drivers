//! One association per boot, with DMA storage retained through power-off.
//! Offline candidate; this is not a drain witness or a resident adapter.
use crate::dma::{Region, WIFI_DMA_SIZE};

/// The adapter must obtain exclusive, locked, physically contiguous storage
/// from a boot-lifetime owner before enabling the card. No foreground DOS
/// allocation is a valid owner. This interface deliberately has no release.
pub trait BootDmaPlatform {
    /// Verify the pinned endpoint and clean initial state, including no
    /// previous DMA under this boot's owner. Disable child bus mastering if
    /// needed and verify it is off. No descriptor or DMA memory writes here.
    fn verify_fresh_idle(&mut self) -> bool;
    /// Reserve exactly one region; any partially acquired memory stays owned.
    /// Linear and physical addresses must identify the same storage.
    fn reserve_for_boot(&mut self, bytes: usize) -> Option<Region>;
    /// Initialize descriptors only while mastering is verified off.
    fn initialize(&mut self, region: Region) -> bool;
    /// Enable bus mastering for the pinned child and read it back.
    fn enable_master(&mut self) -> bool;
    /// Disable new submissions before calling this. Returns engine idle only,
    /// not host-memory drain.
    fn stop_engines(&mut self) -> bool;
    /// Clear and read back the child's bus-master bit. Not a drain witness.
    fn isolate_child(&mut self) -> bool;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Fresh,
    Active(Region),
    /// Session consumed even on failure. No unmap, release, reuse or restart.
    Retained { region: Option<Region>, stopped_and_isolated: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Consumed,
    Preflight,
    Reservation,
    Initialization,
    Mastering,
    CleanupUncertain,
}

pub struct BootDma {
    state: State,
}

impl Default for BootDma {
    fn default() -> Self {
        Self::new()
    }
}

impl BootDma {
    pub const fn new() -> Self {
        Self { state: State::Fresh }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// The owning module cannot unload after any activation attempt; it must
    /// keep DMA and CardBus ownership until a full power-off.
    pub fn can_unload(&self) -> bool {
        self.state == State::Fresh
    }

    pub fn start(&mut self, io: &mut impl BootDmaPlatform) -> Result<Region, Error> {
        if self.state != State::Fresh {
            return Err(Error::Consumed);
        }
        self.retain(None, false);
        if !io.verify_fresh_idle() {
            return Err(Error::Preflight);
        }
        let raw = io.reserve_for_boot(WIFI_DMA_SIZE).ok_or(Error::Reservation)?;
        self.retain(Some(raw), false);
        let region = Region::new(raw.linear, raw.physical).ok_or(Error::Reservation)?;
        // Initialization and a failed enable may have altered hardware state.
        // Burn the session and stop both the engine and child on either error.
        if !io.initialize(region) {
            return self.fail_start(io, region, Error::Initialization);
        }
        if !io.enable_master() {
            return self.fail_start(io, region, Error::Mastering);
        }
        self.state = State::Active(region);
        Ok(region)
    }

    pub fn stop(&mut self, io: &mut impl BootDmaPlatform) -> Result<(), Error> {
        let State::Active(region) = self.state else {
            return if self.state == State::Fresh { Ok(()) } else { Err(Error::Consumed) };
        };
        self.finish(io, region)
    }

    fn retain(&mut self, region: Option<Region>, stopped_and_isolated: bool) {
        self.state = State::Retained { region, stopped_and_isolated };
    }

    fn finish(&mut self, io: &mut impl BootDmaPlatform, region: Region) -> Result<(), Error> {
        self.retain(Some(region), false);
        let stopped = io.stop_engines();
        let isolated = io.isolate_child();
        if stopped && isolated {
            self.retain(Some(region), true);
            Ok(())
        } else {
            Err(Error::CleanupUncertain)
        }
    }

    fn fail_start(
        &mut self, io: &mut impl BootDmaPlatform, region: Region, error: Error,
    ) -> Result<Region, Error> {
        self.finish(io, region)?;
        Err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;
    extern crate std;

    const REGION: Region = Region { linear: 0x24000, physical: 0x40000 };

    #[derive(Default)]
    struct Mock {
        calls: Vec<&'static str>,
        fail: Option<&'static str>,
        bad_region: bool,
    }

    impl Mock {
        fn step(&mut self, call: &'static str) -> bool {
            self.calls.push(call);
            self.fail != Some(call)
        }
    }

    impl BootDmaPlatform for Mock {
        fn verify_fresh_idle(&mut self) -> bool { self.step("verify") }

        fn reserve_for_boot(&mut self, bytes: usize) -> Option<Region> {
            assert_eq!(bytes, WIFI_DMA_SIZE);
            self.step("reserve").then_some(if self.bad_region {
                Region { linear: REGION.linear, physical: 0 }
            } else {
                REGION
            })
        }

        fn initialize(&mut self, region: Region) -> bool {
            assert_eq!(region, REGION);
            self.step("initialize")
        }

        fn enable_master(&mut self) -> bool { self.step("enable") }
        fn stop_engines(&mut self) -> bool { self.step("stop") }
        fn isolate_child(&mut self) -> bool { self.step("isolate") }
    }

    #[test]
    fn successful_stop_retains_the_region_and_forbids_a_second_session() {
        let mut dma = BootDma::new();
        let mut io = Mock::default();
        assert!(dma.can_unload());
        assert_eq!(dma.stop(&mut io), Ok(()));
        assert_eq!(dma.start(&mut io), Ok(REGION));
        assert_eq!(dma.start(&mut io), Err(Error::Consumed));
        assert_eq!(dma.stop(&mut io), Ok(()));
        assert_eq!(dma.state(), State::Retained {
            region: Some(REGION), stopped_and_isolated: true,
        });
        assert!(!dma.can_unload());
        assert_eq!(dma.start(&mut io), Err(Error::Consumed));
        assert_eq!(dma.stop(&mut io), Err(Error::Consumed));
        assert_eq!(io.calls, ["verify", "reserve", "initialize", "enable", "stop", "isolate"]);
    }

    #[test]
    fn preflight_and_reservation_fail_before_descriptor_writes() {
        for (fail, bad_region, error, calls) in [
            (Some("verify"), false, Error::Preflight, &["verify"][..]),
            (Some("reserve"), false, Error::Reservation, &["verify", "reserve"][..]),
            (None, true, Error::Reservation, &["verify", "reserve"][..]),
        ] {
            let mut dma = BootDma::new();
            let mut io = Mock { fail, bad_region, ..Mock::default() };
            assert_eq!(dma.start(&mut io), Err(error));
            assert!(!dma.can_unload());
            assert_eq!(dma.start(&mut io), Err(Error::Consumed));
            assert_eq!(io.calls, calls);
            if bad_region {
                assert!(matches!(dma.state(), State::Retained { region: Some(_), .. }));
            }
        }
    }

    #[test]
    fn failed_init_or_master_enable_still_stops_and_isolates_once() {
        for (fail, expected) in [
            ("initialize", Error::Initialization), ("enable", Error::Mastering),
        ] {
            let mut dma = BootDma::new();
            let mut io = Mock { fail: Some(fail), ..Mock::default() };
            assert_eq!(dma.start(&mut io), Err(expected));
            assert_eq!(dma.state(), State::Retained {
                region: Some(REGION), stopped_and_isolated: true,
            });
            assert_eq!(dma.stop(&mut io), Err(Error::Consumed));
            assert_eq!(&io.calls[io.calls.len() - 2..], ["stop", "isolate"]);
            assert_eq!(io.calls.contains(&"enable"), fail == "enable");
        }
    }

    #[test]
    fn failed_stop_or_isolation_never_releases_or_retries() {
        for fail in ["stop", "isolate"] {
            let mut dma = BootDma::new();
            let mut io = Mock::default();
            dma.start(&mut io).unwrap();
            io.fail = Some(fail);
            assert_eq!(dma.stop(&mut io), Err(Error::CleanupUncertain));
            assert_eq!(dma.state(), State::Retained {
                region: Some(REGION), stopped_and_isolated: false,
            });
            assert_eq!(dma.stop(&mut io), Err(Error::Consumed));
            assert_eq!(dma.start(&mut io), Err(Error::Consumed));
            assert!(!dma.can_unload());
            assert_eq!(io.calls, ["verify", "reserve", "initialize", "enable", "stop", "isolate"]);
        }
    }
}
