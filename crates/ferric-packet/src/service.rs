//! Reusable Crynwr packet service. The provider supplies transport and
//! validated DOS copies; this state owns the frame until the callback finishes.

use crate::{
    Error, PacketStats, Receivers,
    receive::{Completion, Destination, ReceiveCycle, Reply, Request},
    transmit::{self, MAX_ETHERNET_BYTES, MIN_ETHERNET_BYTES, Outcome},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upcall {
    Request(Request),
    Complete(Completion),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeError {
    UnknownHandle,
    InvalidMode,
}

pub struct PacketService<const N: usize, const RX: usize> {
    receivers: Receivers<N>,
    mode: u16,
    frame: [u8; RX],
    cycle: ReceiveCycle,
    stats: PacketStats,
}

impl<const N: usize, const RX: usize> PacketService<N, RX> {
    pub const fn new() -> Self {
        Self {
            receivers: Receivers::new(),
            mode: 3,
            frame: [0; RX],
            cycle: ReceiveCycle::new(),
            stats: PacketStats::new(),
        }
    }

    pub fn busy(&self) -> bool {
        self.cycle.active_handle().is_some() || self.receivers.busy()
    }

    pub fn has_handle(&self, handle: usize) -> bool {
        self.receivers.receiver(handle).is_some()
    }

    pub fn register(&mut self, filter: Option<u16>, callback: u32) -> Result<usize, Error> {
        self.receivers.register(filter, callback)
    }

    /// Release remains callable offline, but never while this handle is in flight.
    pub fn release(&mut self, handle: usize) -> Result<(), Error> {
        self.receivers.release(handle, self.cycle.active_handle())
    }

    pub fn set_mode(&mut self, handle: usize, mode: u16) -> Result<(), ModeError> {
        self.mode(handle)?;
        if !(1..=3).contains(&mode) {
            return Err(ModeError::InvalidMode);
        }
        self.mode = mode;
        Ok(())
    }

    pub fn mode(&self, handle: usize) -> Result<u16, ModeError> {
        if self.has_handle(handle) {
            Ok(self.mode)
        } else {
            Err(ModeError::UnknownHandle)
        }
    }

    pub fn stats(&self) -> &PacketStats {
        &self.stats
    }

    pub fn send<T>(
        &mut self,
        length: usize,
        validate: impl FnOnce(usize) -> Option<T>,
        send: impl FnOnce(T, usize) -> bool,
    ) -> Outcome {
        transmit::submit(&mut self.stats, length, validate, send)
    }

    /// Never repoll hardware while a callback owns the frame. If a copy
    /// already succeeded, completion goes out even after the link is lost.
    pub fn poll(
        &mut self,
        link_ready: impl FnOnce() -> bool,
        receive: impl FnOnce(&mut [u8]) -> usize,
    ) -> Option<Upcall> {
        if let Some(done) = self.cycle.completion() {
            return Some(Upcall::Complete(done));
        }
        if self.cycle.active_handle().is_some() || !link_ready() {
            return None;
        }
        let len = receive(&mut self.frame);
        if !(MIN_ETHERNET_BYTES..=MAX_ETHERNET_BYTES).contains(&len) {
            return None;
        }
        let frame = self.frame.get(..len)?;
        let next = self
            .receivers
            .route(self.mode, frame)
            .and_then(|target| self.cycle.start(target, len));
        if next.is_none() {
            self.stats.record_rx_drop();
        }
        next.map(Upcall::Request)
    }

    pub fn reply(
        &mut self,
        destination: Destination,
        copy: impl FnOnce(Destination, &[u8]) -> bool,
    ) -> Reply {
        let frame = &self.frame;
        let reply = self
            .cycle
            .reply(destination, |dest, len| copy(dest, &frame[..len]));
        match reply {
            Reply::Copied(len) => self.stats.record_rx(len as u32),
            Reply::Dropped => self.stats.record_rx_drop(),
            _ => {}
        }
        reply
    }
}

impl<const N: usize, const RX: usize> Default for PacketService<N, RX> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: Destination = Destination {
        segment: 0x2345,
        offset: 16,
    };

    fn no_read(_: &mut [u8]) -> usize {
        panic!("polled transport while offline or in flight")
    }

    fn no_copy(_: Destination, _: &[u8]) -> bool {
        panic!("unexpected client copy")
    }

    fn ethernet(dest: [u8; 6], ethertype: u16) -> [u8; 60] {
        let mut frame = [0x5a; 60];
        frame[..6].copy_from_slice(&dest);
        frame[12..14].copy_from_slice(&ethertype.to_be_bytes());
        frame
    }

    #[test]
    fn finishes_one_copy_and_unpins_receiver_even_if_link_disappears() {
        let mut service = PacketService::<4, 1600>::new();
        let h = service.register(Some(0x0800), 0x23450016).unwrap();
        let other = service.register(Some(0x0806), 0x34560002).unwrap();
        let bytes = ethernet([2; 6], 0x0800);
        let Some(Upcall::Request(req)) = service.poll(
            || true,
            |b| {
                b[..bytes.len()].copy_from_slice(&bytes);
                bytes.len()
            },
        ) else {
            panic!("missing buffer request");
        };
        assert_eq!(req.receiver.handle, h);
        assert_eq!(req.receiver.receiver, 0x23450016);
        assert_eq!(req.length, bytes.len());
        assert_eq!(service.poll(|| panic!("already waiting"), no_read), None);
        assert_eq!(service.release(h), Err(Error::ReceiverBusy));
        assert_eq!(service.release(other), Ok(()));
        assert_eq!(
            service.reply(CLIENT, |dest, b| dest == CLIENT && b == bytes),
            Reply::Copied(60)
        );
        assert_eq!(
            service.poll(|| false, no_read),
            Some(Upcall::Complete(Completion {
                request: req,
                destination: CLIENT
            }))
        );
        assert_eq!(service.release(h), Err(Error::ReceiverBusy));
        assert_eq!(service.reply(CLIENT, no_copy), Reply::Finished);
        assert_eq!(service.reply(CLIENT, no_copy), Reply::NoPending);
        assert_eq!(service.poll(|| false, no_read), None);
        assert_eq!(service.release(h), Ok(()));
        assert!(!service.busy());
        assert_eq!(*service.stats().words(), [1, 0, 60, 0, 0, 0, 0]);
    }

    #[test]
    fn declined_client_buffer_and_filtered_frames_have_distinct_lifecycles() {
        let mut service = PacketService::<4, 1600>::new();
        let h = service.register(Some(0x0800), 5).unwrap();
        assert_eq!(service.set_mode(2, 0), Err(ModeError::UnknownHandle));
        assert_eq!(service.set_mode(h, 0), Err(ModeError::InvalidMode));
        assert_eq!(service.mode(h), Ok(3));
        assert_eq!(service.set_mode(h, 2), Ok(()));
        let broadcast = ethernet([255; 6], 0x0800);
        let poll_broadcast = |b: &mut [u8]| {
            b[..60].copy_from_slice(&broadcast);
            60
        };
        assert_eq!(service.poll(|| true, poll_broadcast), None);
        assert_eq!(service.set_mode(h, 3), Ok(()));
        assert!(matches!(
            service.poll(|| true, poll_broadcast),
            Some(Upcall::Request(_))
        ));
        assert_eq!(service.reply(CLIENT, |_, _| false), Reply::Dropped);
        assert_eq!(service.poll(|| false, no_read), None);
        assert_eq!(service.release(h), Ok(()));
        assert_eq!(*service.stats().words(), [0, 0, 0, 0, 0, 0, 2]);
    }

    #[test]
    fn provider_length_is_bounded_and_send_uses_same_stats() {
        let mut service = PacketService::<4, 64>::new();
        service.register(None, 5).unwrap();
        for n in [0, 13, 65, 1514, 1515, usize::MAX] {
            assert_eq!(service.poll(|| true, |_| n), None);
        }
        assert_eq!(
            service.send(60, |_| Some(7), |token, n| token == 7 && n == 60),
            Outcome::Accepted
        );
        assert_eq!(
            service.send(13, |_| Some(7), |_, _| panic!("runt reached provider")),
            Outcome::Failed
        );
        assert_eq!(*service.stats().words(), [0, 1, 0, 60, 0, 1, 0]);
    }
}
