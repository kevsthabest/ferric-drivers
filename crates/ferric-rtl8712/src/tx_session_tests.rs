//! End-to-end host fixture: real DWA session and EHCI ownership gate,
//! simulated registers, lease and backing allocation. Nothing touches USB.
extern crate std;

use self::std::boxed::Box;
use core::{cell::Cell, num::NonZeroU32};
use ferric_ehci::{
    bulk::{Chain, high_speed_out},
    provider_arena::{Arena, Error as ArenaError, Outcome, Schedule},
    queue::{Pid, Qtd},
    retire::{AsyncIo, Observation},
};
use wifi_core::frame::encap_eth_to_80211;

use crate::{
    transport::{Error, Lease, Provider, Session, TIMEOUT_MS, TxError},
    tx::{self, Rate},
    usb::{Configuration, Device, Endpoint, Profile, Speed, tests::DEVICE},
};

const RECORD: usize = 110;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResultKind {
    Exact,
    Short,
    Uncertain,
}

struct Staging {
    frame: [u8; RECORD],
    chain: Option<Chain>,
}

struct Controller<'a> {
    view: Observation,
    grants_ack: &'a Cell<bool>,
    publish_ok: bool,
    rings: usize,
    publications: usize,
    bytes: [u8; RECORD],
}

impl AsyncIo for Controller<'_> {
    fn publish_unlink(&mut self) -> bool {
        true
    }

    fn sample(&mut self) -> Option<Observation> {
        if self.view.doorbell_pending && self.grants_ack.get() {
            self.view.doorbell_pending = false;
            self.view.async_advance = true;
        }
        Some(self.view)
    }

    fn clear_async_advance(&mut self) {
        self.view.async_advance = false;
    }

    fn ring_async_doorbell(&mut self) {
        self.rings += 1;
        self.view.doorbell_pending = !self.grants_ack.get();
        self.view.async_advance = self.grants_ack.get();
    }
}

impl Schedule<Box<Staging>> for Controller<'_> {
    fn identity(&self) -> NonZeroU32 {
        NonZeroU32::new(1).unwrap()
    }

    fn publish(&mut self, image: &Box<Staging>) -> bool {
        let descriptors = image.chain.as_ref().unwrap().descriptors();
        assert_eq!(descriptors.len(), 1);
        assert_eq!(Qtd::bytes_remaining(descriptors[0].token) as usize, RECORD);
        assert_eq!((descriptors[0].token >> 8) & 3, Pid::Out as u32);
        self.bytes = image.frame;
        self.publications += 1;
        self.publish_ok
    }
}

struct FakeProvider<'a> {
    arena: Arena<Box<Staging>, Lease>,
    controller: Controller<'a>,
    result: ResultKind,
    limit: usize,
    pending: bool,
    releases: usize,
    last_collected: Option<Outcome>,
}

impl<'a> FakeProvider<'a> {
    fn new(result: ResultKind, grants_ack: &'a Cell<bool>) -> Self {
        Self {
            arena: Arena::new(Box::new(Staging {
                frame: [0; RECORD],
                chain: None,
            })),
            controller: Controller {
                view: Observation {
                    async_schedule_active: true,
                    doorbell_pending: false,
                    async_advance: false,
                },
                grants_ack,
                publish_ok: result != ResultKind::Uncertain,
                rings: 0,
                publications: 0,
                bytes: [0; RECORD],
            },
            result,
            limit: RECORD,
            pending: false,
            releases: 0,
            last_collected: None,
        }
    }

    fn retire(&mut self, lease: Lease) -> Result<(), Error> {
        if !self.pending {
            return Ok(());
        }
        for _ in 0..8 {
            if self
                .arena
                .poll(lease, &mut self.controller)
                .map_err(|_| Error::Fault)?
            {
                self.last_collected = Some(
                    self.arena
                        .collect(lease, |result, staging| {
                            assert_eq!(staging.frame, self.controller.bytes);
                            result
                        })
                        .map_err(|_| Error::Fault)?,
                );
                self.pending = false;
                return Ok(());
            }
        }
        Err(Error::NotQuiescent)
    }
}

impl Provider for FakeProvider<'_> {
    fn claim(&mut self, _: &Profile) -> Result<Lease, Error> {
        let lease = Lease {
            handle: NonZeroU32::new(1).unwrap(),
            generation: NonZeroU32::new(2).unwrap(),
            max_bulk_out: self.limit,
        };
        self.arena.claim(lease).map_err(|_| Error::Busy)?;
        Ok(lease)
    }

    fn control(&mut self, _: Lease, _: [u8; 8], _: &mut [u8], _: u16) -> Result<usize, Error> {
        panic!("unexpected control request")
    }

    fn bulk_read(&mut self, _: Lease, _: Endpoint, _: &mut [u8], _: u16) -> Result<usize, Error> {
        panic!("unexpected bulk IN")
    }

    fn bulk_write(
        &mut self,
        lease: Lease,
        ep: Endpoint,
        data: &[u8],
        timeout: u16,
    ) -> Result<usize, Error> {
        assert_eq!(
            (ep.address, ep.max_packet, data.len(), timeout),
            (6, 512, RECORD, TIMEOUT_MS)
        );
        // Synthetic addresses for descriptor arithmetic, not Rust pointers.
        let chain = high_speed_out(0x10000, 0x90000, data.len()).unwrap();
        let published = self
            .arena
            .submit(lease, &mut self.controller, data.len(), |image| {
                image.frame.copy_from_slice(data);
                image.chain = Some(chain);
            });
        match published {
            Ok(()) => {}
            Err(ArenaError::PublishUncertain) => {
                self.pending = true;
                return Err(Error::Timeout);
            }
            Err(_) => return Err(Error::Busy),
        }
        self.pending = true;
        let actual = if self.result == ResultKind::Short {
            data.len() - 1
        } else {
            data.len()
        };
        self.arena
            .begin_retire(lease, Outcome::Complete { actual })
            .unwrap();
        if self.result == ResultKind::Exact {
            self.retire(lease)?;
        }
        Ok(actual)
    }

    fn cancel_and_drain(&mut self, lease: Lease, timeout: u16) -> Result<(), Error> {
        assert_eq!(timeout, TIMEOUT_MS);
        self.retire(lease)
    }

    fn release(&mut self, lease: Lease) -> Result<(), Error> {
        self.arena
            .release(lease, |_| {
                self.releases += 1;
                true
            })
            .map_err(|_| Error::NotQuiescent)
    }
}

fn profile() -> Profile {
    let mut desc = [0; 46];
    desc[..18].copy_from_slice(&[
        9, 2, 46, 0, 1, 1, 0, 128, 50, 9, 4, 0, 0, 4, 0xff, 0xff, 0xff, 0,
    ]);
    for (d, a) in desc[18..].chunks_exact_mut(7).zip([0x83, 4, 6, 0xd]) {
        d.copy_from_slice(&[7, 5, a, 2, 0, 2, 0]);
    }
    Profile {
        device: Device::parse(&DEVICE).unwrap(),
        config: Configuration::parse(&desc, Speed::High).unwrap(),
    }
}

fn frame() -> [u8; 78] {
    let mut eth = [0x27; 60];
    eth[..6].fill(0xff);
    eth[12..14].copy_from_slice(&0x0806u16.to_be_bytes());
    let mut mpdu = [0; 78];
    assert_eq!(
        encap_eth_to_80211(&mut mpdu, &eth, &[2; 6], &[4; 6], 1, None),
        78
    );
    mpdu
}

#[test]
fn routes_shared_frame_and_collects_exact_transfer_only_after_retirement() {
    let p = profile();
    let ack = Cell::new(true);
    let mut provider = FakeProvider::new(ResultKind::Exact, &ack);
    let mut session = Session::open(&mut provider, p, &p).unwrap();
    assert_eq!(
        session.transmit_legacy(&frame(), 3, Rate::Basic1Mbps, &mut [0; RECORD]),
        Ok(())
    );
    assert_eq!(session.stop(), Ok(()));
    assert_eq!(provider.controller.rings, 1);
    assert_eq!(provider.controller.publications, 1);
    assert_eq!(&provider.controller.bytes[32..], &frame());
    assert_eq!(
        provider.last_collected,
        Some(Outcome::Complete { actual: RECORD })
    );
    assert_eq!(provider.releases, 1);
}

#[test]
fn short_and_ambiguous_results_retain_until_fresh_ack_and_do_not_retry() {
    let p = profile();
    for (kind, initial_error, verdict) in [
        (
            ResultKind::Short,
            Error::Short,
            Outcome::Complete { actual: RECORD - 1 },
        ),
        (ResultKind::Uncertain, Error::Timeout, Outcome::Fault),
    ] {
        let ack = Cell::new(false);
        let mut provider = FakeProvider::new(kind, &ack);
        // An old IAA bit is not proof for this transfer.
        provider.controller.view.async_advance = true;
        let mut session = Session::open(&mut provider, p, &p).unwrap();
        let mut scratch = [0; RECORD];
        assert_eq!(
            session.transmit_legacy(&frame(), 1, Rate::Firmware, &mut scratch),
            Err(TxError::Transport(initial_error))
        );
        // The provider owns a distinct copy even when the caller can reuse
        // scratch for unrelated computation.
        scratch.fill(0xc5);
        for _ in 0..2 {
            assert_eq!(
                session.transmit_legacy(&frame(), 2, Rate::Firmware, &mut scratch),
                Err(TxError::Transport(Error::NotQuiescent))
            );
            assert_eq!(scratch, [0xc5; RECORD]);
            assert_eq!(session.stop(), Err(Error::NotQuiescent));
        }
        ack.set(true);
        assert_eq!(session.stop(), Ok(()));
        assert_eq!(
            session.transmit_legacy(&frame(), 2, Rate::Firmware, &mut scratch),
            Err(TxError::Transport(Error::Closed))
        );
        assert_eq!(provider.controller.publications, 1);
        assert_eq!(provider.controller.rings, 1);
        assert_eq!(&provider.controller.bytes[32..], &frame());
        assert_eq!(provider.last_collected, Some(verdict));
        assert_eq!(provider.releases, 1);
    }
}

#[test]
fn preflight_and_framing_failure_never_publish_or_poison_a_healthy_session() {
    let p = profile();
    let ack = Cell::new(true);
    let mut provider = FakeProvider::new(ResultKind::Exact, &ack);
    provider.limit = RECORD - 1;
    let mut session = Session::open(&mut provider, p, &p).unwrap();
    let mut scratch = [0xc5; RECORD];
    assert_eq!(
        session.transmit_legacy(&frame(), 1, Rate::Firmware, &mut scratch),
        Err(TxError::Transport(Error::InvalidLength))
    );
    assert_eq!(scratch, [0xc5; RECORD]);
    assert_eq!(session.stop(), Ok(()));
    assert_eq!(provider.controller.publications, 0);

    let mut provider = FakeProvider::new(ResultKind::Exact, &ack);
    let mut session = Session::open(&mut provider, p, &p).unwrap();
    let mut mpdu = frame();
    mpdu[1] |= 0x40;
    assert_eq!(
        session.transmit_legacy(&mpdu, 1, Rate::Firmware, &mut scratch),
        Err(TxError::Framing(tx::Error::UnsupportedFrame))
    );
    assert_eq!(scratch, [0xc5; RECORD]);
    assert_eq!(
        session.transmit_legacy(&frame(), 1, Rate::Firmware, &mut scratch),
        Ok(())
    );
    assert_eq!(session.stop(), Ok(()));
    assert_eq!(provider.controller.publications, 1);
}
