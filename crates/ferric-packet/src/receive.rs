//! Crynwr receive upcalls: request a client buffer, then notify it after
//! copying. The resident shim owns memory validation, copying and ABI
//! marshalling; this state machine never dereferences a DOS pointer.
use crate::Delivery;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destination {
    pub segment: u16,
    pub offset: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub receiver: Delivery,
    pub length: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub request: Request,
    pub destination: Destination,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Copied(usize),
    Dropped,
    Finished,
    NoPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Waiting(Request),
    Complete(Completion),
}

pub struct ReceiveCycle(Phase);

impl ReceiveCycle {
    pub const fn new() -> Self {
        Self(Phase::Idle)
    }

    pub fn active_handle(&self) -> Option<usize> {
        match self.0 {
            Phase::Idle => None,
            Phase::Waiting(request) => Some(request.receiver.handle),
            Phase::Complete(completion) => Some(completion.request.receiver.handle),
        }
    }

    pub fn start(&mut self, receiver: Delivery, length: usize) -> Option<Request> {
        if self.0 != Phase::Idle || receiver.handle == 0 || !(14..=1514).contains(&length) {
            return None;
        }
        let request = Request { receiver, length };
        self.0 = Phase::Waiting(request);
        Some(request)
    }

    pub fn completion(&self) -> Option<Completion> {
        match self.0 {
            Phase::Complete(c) => Some(c),
            _ => None,
        }
    }

    /// The first callback returns a destination. The copy closure must
    /// validate it and copy exactly the saved frame length. An invalid
    /// destination skips the final callback. The second reply releases
    /// the in-flight handle and cannot trigger another copy.
    pub fn reply(
        &mut self,
        destination: Destination,
        copy: impl FnOnce(Destination, usize) -> bool,
    ) -> Reply {
        match self.0 {
            Phase::Waiting(request) => {
                if copy(destination, request.length) {
                    self.0 = Phase::Complete(Completion {
                        request,
                        destination,
                    });
                    Reply::Copied(request.length)
                } else {
                    self.0 = Phase::Idle;
                    Reply::Dropped
                }
            }
            Phase::Complete(_) => {
                self.0 = Phase::Idle;
                Reply::Finished
            }
            Phase::Idle => Reply::NoPending,
        }
    }
}

impl Default for ReceiveCycle {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, Receivers};

    #[test]
    fn holds_registration_across_both_callbacks_and_counts_one_copy() {
        let mut table = Receivers::<4>::new();
        let handle = table.register(None, 0x12340056).unwrap();
        let who = Delivery {
            handle,
            receiver: 0x12340056,
        };
        let ptr = Destination {
            segment: 0x1357,
            offset: 0x42,
        };
        let mut cycle = ReceiveCycle::new();
        let first = cycle.start(who, 60).unwrap();
        assert_eq!(cycle.completion(), None);
        assert_eq!(
            table.release(handle, cycle.active_handle()),
            Err(Error::ReceiverBusy)
        );
        assert_eq!(cycle.start(who, 80), None);
        assert_eq!(
            cycle.reply(ptr, |dest, len| dest == ptr && len == 60),
            Reply::Copied(60)
        );
        assert_eq!(
            cycle.completion(),
            Some(Completion {
                request: first,
                destination: ptr
            })
        );
        assert_eq!(
            table.release(handle, cycle.active_handle()),
            Err(Error::ReceiverBusy)
        );
        assert_eq!(
            cycle.reply(ptr, |_, _| panic!("duplicate copy")),
            Reply::Finished
        );
        assert_eq!(cycle.completion(), None);
        assert_eq!(table.release(handle, cycle.active_handle()), Ok(()));
        assert_eq!(
            cycle.reply(ptr, |_, _| panic!("unsolicited copy")),
            Reply::NoPending
        );
    }

    #[test]
    fn bad_or_declined_buffer_drops_without_second_callback() {
        let who = Delivery {
            handle: 1,
            receiver: 1,
        };
        let ptr = Destination {
            segment: 0,
            offset: 0,
        };
        let mut cycle = ReceiveCycle::new();
        assert_eq!(cycle.start(who, 13), None);
        assert_eq!(cycle.start(who, 1515), None);
        assert_eq!(cycle.start(Delivery { handle: 0, ..who }, 14), None);
        assert!(cycle.start(who, 14).is_some());
        assert_eq!(cycle.reply(ptr, |_, _| false), Reply::Dropped);
        assert_eq!(cycle.active_handle(), None);
        assert_eq!(cycle.completion(), None);
        assert!(cycle.start(who, 1514).is_some());
    }
}
