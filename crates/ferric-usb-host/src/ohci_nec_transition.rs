// SPDX-License-Identifier: GPL-2.0-only
//! Narrow bridge between a same-boot firmware acknowledgment and stock OHCI
//! admission. Never infers PCI DMA drain or releases old memory.

use crate::ohci_idle::IdleError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Before(IdleError),
    CommandUnverified,
    After(IdleError),
}

pub trait TransitionIo {
    // Must check identity, aperture, PCI command and ownership on every call.
    fn idle_under(&mut self, command: u16) -> Result<(), IdleError>;
    // Must recheck the original binding immediately before the single write.
    fn clear_master_once(&mut self) -> bool;
}

/// Called only with a retained, acknowledged release in the same transaction.
pub fn reach_master_off(io: &mut impl TransitionIo) -> Result<(), Error> {
    io.idle_under(6).map_err(Error::Before)?;
    if !io.clear_master_once() {
        return Err(Error::CommandUnverified);
    }
    io.idle_under(2).map_err(Error::After)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    struct Fixture {
        before: Result<(), IdleError>,
        write: bool,
        after: Result<(), IdleError>,
        calls: Vec<u16>,
    }

    impl TransitionIo for Fixture {
        fn idle_under(&mut self, command: u16) -> Result<(), IdleError> {
            self.calls.push(command);
            match command {
                6 => self.before,
                2 => self.after,
                _ => panic!("unexpected command"),
            }
        }
        fn clear_master_once(&mut self) -> bool {
            self.calls.push(0);
            self.write
        }
    }

    #[test]
    fn refuse_active_published_reclaimed_or_unreadable_before_the_write() {
        for reason in [IdleError::ControllerActive, IdleError::PublishedQueue,
            IdleError::FirmwareOwned, IdleError::Unavailable, IdleError::StateChanged]
        {
            let mut f = Fixture { before: Err(reason), write: true, after: Ok(()), calls: Vec::new() };
            assert_eq!(reach_master_off(&mut f), Err(Error::Before(reason)));
            assert_eq!(f.calls, [6]);
        }
    }

    #[test]
    fn ambiguous_clear_never_runs_off_side_check() {
        let mut f = Fixture { before: Ok(()), write: false, after: Ok(()), calls: Vec::new() };
        assert_eq!(reach_master_off(&mut f), Err(Error::CommandUnverified));
        assert_eq!(f.calls, [6, 0]);
    }

    #[test]
    fn off_side_check_is_required_and_has_no_retry() {
        for after in [Err(IdleError::FirmwareOwned), Ok(())] {
            let mut f = Fixture { before: Ok(()), write: true, after, calls: Vec::new() };
            assert_eq!(reach_master_off(&mut f), after.map_err(Error::After));
            assert_eq!(f.calls, [6, 0, 2]);
        }
    }
}

