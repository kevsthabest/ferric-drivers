// SPDX-License-Identifier: GPL-2.0-only
//! DynaBook SS 2000M admission only. No BAR writes, port switches or DMA start.
use crate::{
    ehci_admission::{DmaGeometry, EhciPrepareIo, Error, check_idle, geometry, read_valid},
    ohci_admission::{ARENA_BYTES, PciSnapshot, Slot},
};
use ferric_ehci::regs::cap;

const fn slot(function: u8) -> Slot {
    match Slot::bus0(12, function) {
        Some(s) => s,
        None => unreachable!(),
    }
}
const PRIMARY: u32 = 0xf7eb_f000;
const EHCI: u32 = 0xfe00_0000;
const SECONDARY: u32 = EHCI + 4096;

/// Group custody includes the three PCI functions, both MMIO windows and
/// serialized config access. The backend must prove aperture reservation,
/// size, power and firmware handoff independently. A historical address or
/// an empty PCI census is insufficient. Retain ambiguous claims on failure.
pub trait NecIo: EhciPrepareIo {
    type Group;
    fn claim_group(&mut self) -> Option<Self::Group>;
    fn release_group(&mut self, group: Self::Group);
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Layout {
    /// Recorded HWSCAN state. Requires a separate BAR provisioning transaction.
    Cold,
    /// Memory decode only. Does not establish that either OHCI is running.
    Decoded,
}

/// Classify a bus-0 snapshot in PCI function order without touching MMIO.
pub fn layout(p: [PciSnapshot; 3]) -> Result<Layout, Error> {
    for (i, dev) in p.iter().enumerate() {
        let expected = if i == 2 {
            (0x00e0_1033, 0x0c03_2002)
        } else {
            (0x0035_1033, 0x0c03_1041)
        };
        if (dev.id, dev.class_rev) != expected || dev.command == u16::MAX {
            return Err(Error::ControllerNotReady);
        }
    }
    match (p.map(|d| d.bar0), p.map(|d| d.command & 7)) {
        ([PRIMARY, 0, 0], [0 | 2, 0, 0]) => Ok(Layout::Cold),
        ([PRIMARY, SECONDARY, EHCI], [2, 2, 2]) => Ok(Layout::Decoded),
        _ => Err(Error::ControllerNotReady),
    }
}

fn census(io: &mut impl NecIo) -> Result<[PciSnapshot; 3], Error> {
    let mut read = |n| io.read_pci(slot(n)).ok_or(Error::ControllerNotReady);
    let pci = [read(0)?, read(1)?, read(2)?];
    if layout(pci)? != Layout::Decoded {
        return Err(Error::ControllerNotReady);
    }
    Ok(pci)
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Routes([u8; 5]);

impl Routes {
    /// EHCI 2.2.3 and 2.2.5. HCSPARAMS bit 7 selects explicit nibbles.
    /// The upper three nibbles do not describe implemented ports.
    fn decode(raw: u32) -> Result<Self, Error> {
        let mut ports = [0; 5];
        let mut counts = [0u8; 2];
        for (port, dest) in ports.iter_mut().enumerate() {
            *dest = ((raw >> (port * 4)) & 15) as u8;
            let count = counts
                .get_mut(*dest as usize)
                .ok_or(Error::InvalidCapabilities)?;
            *count += 1;
            if *count > 3 {
                return Err(Error::InvalidCapabilities);
            }
        }
        Ok(Self(ports))
    }

    pub fn companion(self, port: u8) -> Option<u8> {
        self.0.get(port as usize).copied()
    }
}

fn inspect(io: &mut impl NecIo) -> Result<(Routes, u32), Error> {
    let mut reg = |offset| read_valid(io.read_mmio(EHCI, offset));
    // Exact Stage H signature. Keep generic EHCI 1.x admission unchanged.
    if reg(cap::CAPLENGTH)? != 0x0095_0020
        || reg(cap::HCSPARAMS)? != 0x2395
        || reg(cap::HCCPARAMS)? != 2
    {
        return Err(Error::InvalidCapabilities);
    }
    let routes = Routes::decode(reg(cap::HCSP_PORTROUTE)?)?;
    Ok((routes, check_idle(io, EHCI, 0x20)?))
}

#[must_use = "release the unpublished pin and group before discarding"]
pub struct Prepared<G, P> {
    group: G,
    pin: P,
    dma: DmaGeometry,
    routes: Routes,
}

impl<G, P> Prepared<G, P> {
    pub fn geometry(&self) -> DmaGeometry {
        self.dma
    }
    pub fn routes(&self) -> Routes {
        self.routes
    }

    /// # Safety
    /// Only while no DMA address has been published and all functions remain stopped.
    pub unsafe fn release_unstarted(self, io: &mut impl NecIo<Group = G, Pin = P>) {
        io.unpin_unpublished(self.pin);
        io.release_group(self.group);
    }
}

pub fn prepare<I: NecIo>(io: &mut I, arena: u32) -> Result<Prepared<I::Group, I::Pin>, Error> {
    if arena < 0x500
        || arena & 15 != 0
        || arena
            .checked_add(ARENA_BYTES)
            .is_none_or(|end| end > 0xa0000)
    {
        return Err(Error::InvalidArena);
    }
    let group = io.claim_group().ok_or(Error::ClaimRefused)?;
    let attempt = (|| {
        let pci = census(io)?;
        let state = inspect(io)?;
        if census(io)? != pci {
            return Err(Error::StateChanged);
        }
        let (pin, phys) = io
            .pin_contiguous(arena, ARENA_BYTES)
            .ok_or(Error::PinRefused)?;
        let result = (|| {
            let dma = geometry(arena, phys).ok_or(Error::InvalidPhysicalGeometry)?;
            if census(io) != Ok(pci) || inspect(io) != Ok(state) || census(io) != Ok(pci) {
                return Err(Error::StateChanged);
            }
            Ok(dma)
        })();
        match result {
            Ok(dma) => Ok((pin, dma, state.0)),
            Err(e) => {
                io.unpin_unpublished(pin);
                Err(e)
            }
        }
    })();
    match attempt {
        Ok((pin, dma, routes)) => Ok(Prepared {
            group,
            pin,
            dma,
            routes,
        }),
        Err(e) => {
            io.release_group(group);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ohci_admission::PrepareIo;

    const OHCI: PciSnapshot = PciSnapshot {
        id: 0x0035_1033,
        class_rev: 0x0c03_1041,
        command: 2,
        bar0: PRIMARY,
    };
    const PCI: [PciSnapshot; 3] = [
        OHCI,
        PciSnapshot {
            bar0: SECONDARY,
            ..OHCI
        },
        PciSnapshot {
            id: 0x00e0_1033,
            class_rev: 0x0c03_2002,
            command: 2,
            bar0: EHCI,
        },
    ];

    struct Mock {
        pci: [PciSnapshot; 3],
        regs: [u32; 8],
        drift: Option<usize>,
        moved: bool,
        events: std::vec::Vec<&'static str>,
        pinned: bool,
        physical: Option<u32>,
        busy: bool,
    }
    impl Default for Mock {
        fn default() -> Self {
            Self {
                // Synthetic interleaved map and halted state, not a routing capture.
                pci: PCI,
                regs: [0x0095_0020, 0x2395, 2, 0xfff0_1010, 0, 0x1000, 0, 0],
                drift: None,
                moved: false,
                events: std::vec::Vec::new(),
                pinned: false,
                physical: Some(0x20100),
                busy: false,
            }
        }
    }
    impl PrepareIo for Mock {
        type Claim = ();
        type Pin = ();
        fn claim_controller(&mut self, _: Slot) -> Option<()> {
            panic!("partial claim")
        }
        fn release_unstarted(&mut self, _: ()) {
            panic!("partial release")
        }
        fn read_pci(&mut self, s: Slot) -> Option<PciSnapshot> {
            assert_eq!(s.device(), 12);
            let mut p = self.pci[s.function() as usize];
            if self.pinned && self.moved && s.function() == 1 {
                p.bar0 = 0;
            }
            Some(p)
        }
        fn pin_contiguous(&mut self, a: u32, n: u32) -> Option<((), u32)> {
            assert_eq!((a, n), (0x10100, ARENA_BYTES));
            self.events.push("pin");
            self.pinned = self.physical.is_some();
            self.physical.map(|p| ((), p))
        }
        fn unpin_unpublished(&mut self, _: ()) {
            assert!(self.pinned);
            self.pinned = false;
            self.events.push("unpin");
        }
    }
    impl EhciPrepareIo for Mock {
        fn read_extended_pci(&mut self, _: Slot, _: u8) -> Option<u32> {
            panic!("no EECP")
        }
        fn read_mmio(&mut self, bar: u32, offset: u32) -> Option<u32> {
            assert_eq!(bar, EHCI);
            self.events.push("read");
            let i = [0, 4, 8, 12, 32, 36, 40, 96]
                .iter()
                .position(|&x| x == offset)
                .unwrap();
            if self.pinned && self.drift == Some(i) {
                return Some(if i == 3 { 0x11000 } else { self.regs[i] ^ 1 });
            }
            Some(self.regs[i])
        }
    }
    impl NecIo for Mock {
        type Group = ();
        fn claim_group(&mut self) -> Option<()> {
            self.events.push("claim");
            (!self.busy).then_some(())
        }
        fn release_group(&mut self, _: ()) {
            assert!(!self.pinned);
            self.events.push("release");
        }
    }

    #[test]
    fn every_five_port_assignment_is_checked_against_companion_capacity() {
        for bits in 0u32..32 {
            let raw = (0..5).fold(0, |map, i| map | (((bits >> i) & 1) << (4 * i)));
            let routes = Routes::decode(raw);
            assert_eq!(routes.is_ok(), matches!(bits.count_ones(), 2 | 3));
            if let Ok(routes) = routes {
                for i in 0..5 {
                    assert_eq!(routes.companion(i), Some(((bits >> i) & 1) as u8));
                }
            }
        }
    }

    #[test]
    fn nec_095_uses_explicit_map_and_unwinds() {
        let mut io = Mock::default();
        let prepared = prepare(&mut io, 0x10100).ok().unwrap();
        assert_eq!(prepared.geometry().physical(), 0x21000);
        assert_eq!(prepared.routes().companion(1), Some(1));
        assert_eq!(prepared.routes().companion(4), Some(0));
        assert_eq!(prepared.routes().companion(5), None);
        unsafe {
            prepared.release_unstarted(&mut io);
        }
        assert!(io.events.ends_with(&["unpin", "release"]));
    }

    #[test]
    fn cold_partial_or_wrong_pci_never_maps() {
        let mut cold = PCI;
        for p in &mut cold[1..] {
            p.command = 0;
            p.bar0 = 0;
        }
        assert_eq!(layout(cold), Ok(Layout::Cold));
        let mut cases = std::vec![cold];
        for i in 0..3 {
            for field in 0..4 {
                let mut bad = PCI;
                match field {
                    0 => bad[i].id ^= 1,
                    1 => bad[i].class_rev ^= 1,
                    2 => bad[i].command |= 4,
                    _ => bad[i].bar0 = 0,
                }
                cases.push(bad);
            }
        }
        for pci in cases {
            let mut io = Mock {
                pci,
                ..Mock::default()
            };
            assert_eq!(
                prepare(&mut io, 0x10100).err(),
                Some(Error::ControllerNotReady)
            );
            assert_eq!(io.events, ["claim", "release"]);
        }
    }

    #[test]
    fn refuse_unknown_caps_routes_or_running_controller() {
        for (i, value) in [
            (0, 0x0100_0020),
            (1, 0x2315),
            (2, 0x4002),
            (3, 0),
            (3, 0x10201),
            (3, u32::MAX),
            (4, 1),
            (5, 0),
            (6, 1),
            (7, 1),
        ] {
            let mut io = Mock::default();
            io.regs[i] = value;
            assert!(prepare(&mut io, 0x10100).is_err());
            assert!(!io.events.contains(&"pin"));
            assert_eq!(io.events.last(), Some(&"release"));
        }
    }

    #[test]
    fn group_and_pin_failures_return_only_acquired_resources() {
        let mut io = Mock {
            busy: true,
            ..Mock::default()
        };
        assert_eq!(prepare(&mut io, 0x10100).err(), Some(Error::ClaimRefused));
        assert_eq!(io.events, ["claim"]);
        let mut io = Mock {
            physical: None,
            ..Mock::default()
        };
        assert_eq!(prepare(&mut io, 0x10100).err(), Some(Error::PinRefused));
        assert!(io.events.ends_with(&["pin", "release"]));
        let mut io = Mock {
            physical: Some(0x20200),
            ..Mock::default()
        };
        assert_eq!(
            prepare(&mut io, 0x10100).err(),
            Some(Error::InvalidPhysicalGeometry)
        );
        assert!(io.events.ends_with(&["pin", "unpin", "release"]));
    }

    #[test]
    fn recheck_companions_map_and_idle_after_pin() {
        for i in [0, 1, 2, 3, 4, 6, 7, 8] {
            let mut io = Mock {
                drift: Some(i),
                moved: i == 8,
                ..Mock::default()
            };
            assert_eq!(prepare(&mut io, 0x10100).err(), Some(Error::StateChanged));
            assert!(io.events.ends_with(&["unpin", "release"]));
        }
    }
}
