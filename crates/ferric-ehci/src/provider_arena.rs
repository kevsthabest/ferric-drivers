//! Opt-in ownership seam for a future EHCI USB provider, not the resident
//! EHCI/MSC driver. Use the existing qTD planners for descriptor contents.
use crate::retire::{AsyncIo, Gate, Progress};
use core::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    WrongLease,
    WrongSchedule,
    Busy,
    ControllerUnavailable,
    NoTransfer,
    PublishUncertain,
    InterfaceReleaseFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete { actual: usize },
    Stall,
    TimedOut,
    Fault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Published,
    Retiring(Outcome),
    Collectible(Outcome),
}

/// The live adapter is responsible for stable mapped storage, serializing
/// ownership, validating interface generations and publishing descriptors
/// with the required ordering. An error is conservatively treated as a
/// potentially visible publication, not as evidence of a clean abort.
pub trait Schedule<D>: AsyncIo {
    /// Unique for an owned schedule for the lifetime of its arena/lease.
    /// Do not reuse after remapping or controller recovery.
    fn identity(&self) -> NonZeroU32;
    fn publish(&mut self, descriptors: &D) -> bool;
}

/// Owns one arena handle for a single, exclusively controlled schedule.
/// D must own a stable backing allocation (not DMA addresses derived from
/// fields of this movable Rust value). L is the provider's interface lease,
/// including device generation. Do not clone or reissue the backing storage
/// elsewhere. IRQ and port code must honor the same owner.
pub struct Arena<D, L> {
    descriptors: Option<D>,
    lease: Option<L>,
    binding: Option<NonZeroU32>,
    gate: Gate,
    state: State,
    releasing: bool,
    max_actual: usize,
}

impl<D, L: Copy + Eq> Arena<D, L> {
    pub fn new(descriptors: D) -> Self {
        Self {
            descriptors: Some(descriptors),
            lease: None,
            binding: None,
            gate: Gate::default(),
            state: State::Idle,
            releasing: false,
            max_actual: 0,
        }
    }

    /// Attach an interface lease which the provider already acquired from
    /// enumeration. On failure the caller still owns the supplied lease.
    pub fn claim(&mut self, lease: L) -> Result<(), Error> {
        if self.lease.is_some() {
            return Err(Error::Busy);
        }
        self.lease = Some(lease);
        Ok(())
    }

    fn check(&self, lease: L) -> Result<(), Error> {
        if self.lease != Some(lease) {
            return Err(Error::WrongLease);
        }
        Ok(())
    }

    pub fn submit(
        &mut self,
        lease: L,
        schedule: &mut impl Schedule<D>,
        max_actual: usize,
        prepare: impl FnOnce(&mut D),
    ) -> Result<(), Error> {
        self.check(lease)?;
        if self.releasing || self.state != State::Idle {
            return Err(Error::Busy);
        }
        let id = schedule.identity();
        if self.binding.is_some_and(|old| old != id) {
            return Err(Error::WrongSchedule);
        }
        self.gate
            .reserve(schedule)
            .map_err(|_| Error::ControllerUnavailable)?;
        self.binding = Some(id);
        // Set this before exposing storage or invoking any external operation:
        // an incomplete submit cannot leave the arena looking idle.
        self.max_actual = max_actual;
        self.state = State::Published;
        let d = self.descriptors.as_mut().expect("arena owns its storage");
        prepare(d);
        if schedule.publish(d) {
            Ok(())
        } else {
            self.begin_retire(lease, Outcome::Fault)?;
            Err(Error::PublishUncertain)
        }
    }

    /// Call on transfer completion, timeout, or cancel. Repeated retirement
    /// attempts are polled rather than overwriting the original verdict.
    pub fn begin_retire(&mut self, lease: L, outcome: Outcome) -> Result<(), Error> {
        self.check(lease)?;
        if self.state != State::Published {
            return Err(Error::NoTransfer);
        }
        self.gate.request_retirement();
        self.state = State::Retiring(match outcome {
            Outcome::Complete { actual } if actual > self.max_actual => Outcome::Fault,
            result => result,
        });
        Ok(())
    }

    /// Advance a bounded single retirement step. False means retain both
    /// descriptors and the lease, even if a transfer result is known.
    pub fn poll(&mut self, lease: L, schedule: &mut impl Schedule<D>) -> Result<bool, Error> {
        self.check(lease)?;
        if self.binding.is_some_and(|old| old != schedule.identity()) {
            return Err(Error::WrongSchedule);
        }
        match self.state {
            State::Retiring(outcome) => {
                if self.gate.poll(schedule) == Progress::Reusable {
                    self.state = State::Collectible(outcome);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            State::Collectible(_) => Ok(true),
            _ => Err(Error::NoTransfer),
        }
    }

    /// No data inspection/copy is exposed before retirement. The caller
    /// must still interpret the saved result and bound actual byte counts.
    pub fn collect<T>(
        &mut self,
        lease: L,
        finish: impl FnOnce(Outcome, &D) -> T,
    ) -> Result<T, Error> {
        self.check(lease)?;
        let State::Collectible(outcome) = self.state else {
            return Err(Error::Busy);
        };
        let result = finish(
            outcome,
            self.descriptors.as_ref().expect("arena owns its storage"),
        );
        self.state = State::Idle;
        Ok(result)
    }

    /// Release the actual provider lease only after retirement and collection.
    /// A failed release may be retried; until then no new transfer may start.
    pub fn release(
        &mut self,
        lease: L,
        release_interface: impl FnOnce(L) -> bool,
    ) -> Result<(), Error> {
        self.check(lease)?;
        if self.state != State::Idle {
            return Err(Error::Busy);
        }
        self.releasing = true;
        if !release_interface(lease) {
            return Err(Error::InterfaceReleaseFailed);
        }
        self.lease = None;
        self.releasing = false;
        Ok(())
    }
}

impl<D, L> Drop for Arena<D, L> {
    fn drop(&mut self) {
        if (self.lease.is_some() || self.state != State::Idle)
            && let Some(storage) = self.descriptors.take()
        {
            // Leaking is safer than returning an allocation that may remain
            // controller-owned. Never use drop as a recovery mechanism.
            core::mem::forget(storage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retire::Observation;
    use core::cell::Cell;

    struct Mock {
        observation: Option<Observation>,
        id: NonZeroU32,
        published: usize,
        unlinked: usize,
        rings: usize,
        publish_ok: bool,
    }

    impl Mock {
        fn new() -> Self {
            Self {
                observation: Some(Observation {
                    async_schedule_active: true,
                    doorbell_pending: false,
                    async_advance: false,
                }),
                id: NonZeroU32::new(1).unwrap(),
                published: 0,
                unlinked: 0,
                rings: 0,
                publish_ok: true,
            }
        }

        fn ack(&mut self) {
            let o = self.observation.as_mut().unwrap();
            o.doorbell_pending = false;
            o.async_advance = true;
        }
    }

    impl AsyncIo for Mock {
        fn publish_unlink(&mut self) -> bool {
            self.unlinked += 1;
            true
        }
        fn sample(&mut self) -> Option<Observation> {
            self.observation
        }
        fn clear_async_advance(&mut self) {
            self.observation.as_mut().unwrap().async_advance = false;
        }
        fn ring_async_doorbell(&mut self) {
            self.observation.as_mut().unwrap().doorbell_pending = true;
            self.rings += 1;
        }
    }

    impl<D> Schedule<D> for Mock {
        fn identity(&self) -> NonZeroU32 {
            self.id
        }
        fn publish(&mut self, _: &D) -> bool {
            self.published += 1;
            self.publish_ok
        }
    }

    #[test]
    fn absent_ack_blocks_another_write_data_copy_and_physical_lease_release() {
        let mut arena = Arena::new([0_u8; 16]);
        let mut io = Mock::new();
        arena.claim(35).unwrap();
        arena.submit(35, &mut io, 16, |d| d[0] = 42).unwrap();
        arena
            .begin_retire(35, Outcome::Complete { actual: 1 })
            .unwrap();
        for _ in 0..20 {
            assert_eq!(arena.poll(35, &mut io), Ok(false));
            assert_eq!(
                arena.submit(35, &mut io, 16, |_| panic!("descriptor reuse")),
                Err(Error::Busy)
            );
            assert_eq!(
                arena.collect(35, |_, _| panic!("early data copy")),
                Err::<(), _>(Error::Busy)
            );
            assert_eq!(
                arena.release(35, |_| panic!("early broker release")),
                Err(Error::Busy)
            );
        }
        assert_eq!((io.published, io.unlinked, io.rings), (1, 1, 1));
        let mut wrong = Mock::new();
        wrong.id = NonZeroU32::new(2).unwrap();
        wrong.ack();
        assert_eq!(arena.poll(35, &mut wrong), Err(Error::WrongSchedule));
        io.ack();
        assert_eq!(arena.poll(35, &mut io), Ok(false));
        assert_eq!(arena.poll(35, &mut io), Ok(true));
        assert_eq!(
            arena.release(35, |_| panic!("lost completion")),
            Err(Error::Busy)
        );
        let read = arena.collect(35, |status, d| (status, d[0])).unwrap();
        assert_eq!(read, (Outcome::Complete { actual: 1 }, 42));
        assert_eq!(arena.release(35, |lease| lease == 35), Ok(()));
    }

    #[test]
    fn ambiguous_submit_keeps_storage_and_rejects_stale_generation() {
        let mut arena = Arena::new([0_u8; 16]);
        let mut io = Mock::new();
        io.publish_ok = false;
        arena.claim((4, 1)).unwrap();
        assert_eq!(
            arena.submit((4, 1), &mut io, 16, |_| {}),
            Err(Error::PublishUncertain)
        );
        assert_eq!(arena.poll((4, 2), &mut io), Err(Error::WrongLease));
        assert_eq!(arena.claim((4, 2)), Err(Error::Busy));
        assert_eq!(
            arena.release((4, 1), |_| panic!("early release")),
            Err(Error::Busy)
        );
        assert_eq!(arena.poll((4, 1), &mut io), Ok(false));
        assert_eq!(arena.poll((4, 1), &mut io), Ok(false));
        io.ack();
        assert_eq!(arena.poll((4, 1), &mut io), Ok(false));
        assert_eq!(arena.poll((4, 1), &mut io), Ok(true));
        assert_eq!(
            arena.collect((4, 1), |outcome, _| outcome),
            Ok(Outcome::Fault)
        );
        assert_eq!(
            arena.release((4, 1), |_| false),
            Err(Error::InterfaceReleaseFailed)
        );
        assert_eq!(
            arena.submit((4, 1), &mut io, 16, |_| panic!(
                "reuse during failed release"
            )),
            Err(Error::Busy)
        );
        assert_eq!(arena.release((4, 1), |_| true), Ok(()));
        assert_eq!(arena.claim((4, 2)), Ok(()));
        assert_eq!(
            arena.release((4, 1), |_| panic!("stale release")),
            Err(Error::WrongLease)
        );
        assert_eq!(arena.release((4, 2), |_| true), Ok(()));
    }

    #[test]
    fn impossible_actual_length_is_a_fault_and_cannot_bypass_retirement() {
        let mut arena = Arena::new([0_u8; 16]);
        let mut io = Mock::new();
        arena.claim(12).unwrap();
        arena.submit(12, &mut io, 4, |_| {}).unwrap();
        arena
            .begin_retire(12, Outcome::Complete { actual: 5 })
            .unwrap();
        assert_eq!(
            arena.collect(12, |_, _| panic!("not retired")),
            Err::<(), _>(Error::Busy)
        );
        assert_eq!(arena.poll(12, &mut io), Ok(false));
        assert_eq!(arena.poll(12, &mut io), Ok(false));
        io.ack();
        assert_eq!(arena.poll(12, &mut io), Ok(false));
        assert_eq!(arena.poll(12, &mut io), Ok(true));
        assert_eq!(arena.collect(12, |result, _| result), Ok(Outcome::Fault));
        assert_eq!(arena.release(12, |_| true), Ok(()));
    }

    #[test]
    fn destructor_never_frees_a_retained_allocation() {
        struct Owned<'a>(&'a Cell<u8>);
        impl Drop for Owned<'_> {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let freed = Cell::new(0);
        {
            let mut arena = Arena::new(Owned(&freed));
            let mut io = Mock::new();
            arena.claim(7).unwrap();
            arena.submit(7, &mut io, 16, |_| {}).unwrap();
            arena.begin_retire(7, Outcome::TimedOut).unwrap();
        }
        assert_eq!(freed.get(), 0);
        {
            let mut arena = Arena::new(Owned(&freed));
            arena.claim(8).unwrap();
            arena.release(8, |_| true).unwrap();
        }
        assert_eq!(freed.get(), 1);
    }
}
