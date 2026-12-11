// SPDX-License-Identifier: GPL-2.0-only
//! Admission transaction for a standalone OHCI owner. This layer cannot
//! program MMIO, set PCI bus master, or make a physical controller active.

const OHCI_CLASS: u32 = 0x0c0310;
pub const ARENA_BYTES: u32 = 16 * 1024;
const DESCRIPTOR_BYTES: u32 = 0x0c20;
const PCI_MASTER: u16 = 1 << 2;
const MEMORY_BAR_LOW_MASK: u32 = 0x0fff;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Slot {
    device: u8,
    function: u8,
}

impl Slot {
    /// This first activation path is intentionally restricted to PCI bus 0.
    pub const fn bus0(device: u8, function: u8) -> Option<Self> {
        if device < 32 && function < 8 { Some(Self { device, function }) } else { None }
    }
    pub const fn device(self) -> u8 { self.device }
    pub const fn function(self) -> u8 { self.function }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PciSnapshot {
    pub id: u32,
    /// Revision is the low byte; the class + subclass + PI are above it.
    pub class_rev: u32,
    pub bar0: u32,
    pub command: u16,
}

impl PciSnapshot {
    fn bar(&self) -> Option<u32> {
        // Reject I/O BARs, any BAR type other than non-prefetchable 32-bit
        // memory, non-page-aligned starts and inaccessible PCI data.
        if self.id as u16 == 0 || self.id as u16 == u16::MAX
            || self.class_rev >> 8 != OHCI_CLASS
            || self.command == u16::MAX || self.command & PCI_MASTER != 0
            || self.bar0 == 0 || self.bar0 & MEMORY_BAR_LOW_MASK != 0
        {
            return None;
        }
        Some(self.bar0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub arena_linear: u32,
    pub arena_physical: u32,
    pub descriptor_linear: u32,
    pub descriptor_physical: u32,
}

fn conventional_base(linear: u32) -> bool {
    linear >= 0x500 && linear & 15 == 0
        && linear.checked_add(ARENA_BYTES).is_some_and(|end| end <= 0xa0000)
}

impl Geometry {
    pub fn new(linear: u32, phys: u32) -> Option<Self> {
        if !conventional_base(linear) || phys == 0 {
            return None;
        }
        let end = phys.checked_add(ARENA_BYTES)?;
        // Use the first fully aligned 4 KiB hardware page in the arena.
        // This is stricter than the OHCI HCCA's 256-byte alignment and
        // leaves the complete descriptor range within one physical page.
        let page = phys.checked_add(4095)? & !4095;
        if page.checked_add(DESCRIPTOR_BYTES)? > end {
            return None;
        }
        Some(Self {
            arena_linear: linear, arena_physical: phys,
            descriptor_linear: linear.checked_add(page - phys)?, descriptor_physical: page,
        })
    }
}

/// The standalone adapter supplies a broker claim and a physically
/// contiguous VDMAD lease. Any None from claim/pin means nothing acquired.
/// Operations in this trait do not modify PCI config or expose DMA
/// addresses to the controller. If a rollback operation fails, its adapter
/// must keep ownership of that resource and block a new attempt until
/// it can reconcile it; the methods do not authorize a forced release.
pub trait PrepareIo {
    type Claim;
    type Pin;
    fn claim_controller(&mut self, slot: Slot) -> Option<Self::Claim>;
    fn read_pci(&mut self, slot: Slot) -> Option<PciSnapshot>;
    fn pin_contiguous(&mut self, linear: u32, bytes: u32) -> Option<(Self::Pin, u32)>;
    /// Only used for a pin that has never been programmed into hardware.
    fn unpin_unpublished(&mut self, pin: Self::Pin);
    fn release_unstarted(&mut self, claim: Self::Claim);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrepareError {
    InvalidArena,
    ClaimRefused,
    ControllerNotReady,
    PinRefused,
    InvalidPhysicalGeometry,
    ConfigurationChanged,
}

#[must_use = "the caller must retain or explicitly return the unpublished resources"]
pub struct Prepared<Claim, Pin> {
    slot: Slot,
    bar: u32,
    geometry: Geometry,
    claim: Claim,
    pin: Pin,
}
impl<Claim, Pin> Prepared<Claim, Pin> {
    pub fn slot(&self) -> Slot { self.slot }
    pub fn bar(&self) -> u32 { self.bar }
    pub fn geometry(&self) -> Geometry { self.geometry }

    /// This helper never starts a controller.
    ///
    /// # Safety
    /// The caller must not have exposed any address from the geometry
    /// to hardware, or enabled bus mastering for this attempt.
    pub unsafe fn release_unstarted(self, io: &mut impl PrepareIo<Claim = Claim, Pin = Pin>) {
        io.unpin_unpublished(self.pin);
        io.release_unstarted(self.claim);
    }
}

pub fn prepare<P: PrepareIo>(
    io: &mut P, slot: Slot, arena: u32,
) -> Result<Prepared<P::Claim, P::Pin>, PrepareError> {
    if !conventional_base(arena) {
        return Err(PrepareError::InvalidArena);
    }
    let claim = io.claim_controller(slot).ok_or(PrepareError::ClaimRefused)?;
    let Some((pci, bar)) = io.read_pci(slot).and_then(|p| p.bar().map(|bar| (p, bar))) else {
        io.release_unstarted(claim);
        return Err(PrepareError::ControllerNotReady);
    };
    let Some((pin, phys)) = io.pin_contiguous(arena, ARENA_BYTES) else {
        io.release_unstarted(claim);
        return Err(PrepareError::PinRefused);
    };
    let fail = |io: &mut P, pin, claim, error| {
        io.unpin_unpublished(pin);
        io.release_unstarted(claim);
        Err(error)
    };
    let Some(geometry) = Geometry::new(arena, phys) else {
        return fail(io, pin, claim, PrepareError::InvalidPhysicalGeometry);
    };
    if io.read_pci(slot) != Some(pci) {
        return fail(io, pin, claim, PrepareError::ConfigurationChanged);
    }
    Ok(Prepared { slot, bar, geometry, claim, pin })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;
    const SLOT: Slot = Slot { device: 12, function: 0 };
    const PCI: PciSnapshot = PciSnapshot {
        id: 0x00351033, class_rev: (OHCI_CLASS << 8) | 1, bar0: 0xf7ebf000, command: 0,
    };

    struct Mock {
        claim: bool,
        first: Option<PciSnapshot>,
        after: Option<PciSnapshot>,
        phys: Option<u32>,
        reads: usize,
        calls: Vec<&'static str>,
    }

    impl Default for Mock {
        fn default() -> Self {
            Self { claim: true, first: Some(PCI), after: Some(PCI), phys: Some(0x20100), reads: 0, calls: Vec::new() }
        }
    }
    impl PrepareIo for Mock {
        type Claim = u32;
        type Pin = u32;
        fn claim_controller(&mut self, slot: Slot) -> Option<u32> {
            assert_eq!(slot, SLOT);
            self.calls.push("claim");
            self.claim.then_some(11)
        }
        fn read_pci(&mut self, slot: Slot) -> Option<PciSnapshot> {
            assert_eq!(slot, SLOT);
            self.calls.push("read");
            self.reads += 1;
            if self.reads == 1 { self.first } else { self.after }
        }
        fn pin_contiguous(&mut self, linear: u32, bytes: u32) -> Option<(u32, u32)> {
            assert_eq!((linear, bytes), (0x10100, ARENA_BYTES));
            self.calls.push("pin");
            self.phys.map(|phys| (22, phys))
        }
        fn unpin_unpublished(&mut self, pin: u32) {
            assert_eq!(pin, 22);
            self.calls.push("unpin");
        }
        fn release_unstarted(&mut self, claim: u32) {
            assert_eq!(claim, 11);
            self.calls.push("release");
        }
    }

    #[test]
    fn claims_first_and_holds_pin_until_explicit_cancellation() {
        let mut io = Mock::default();
        let p = prepare(&mut io, SLOT, 0x10100).ok().unwrap();
        assert_eq!(p.slot(), SLOT);
        assert_eq!(p.bar(), 0xf7ebf000);
        assert_eq!(p.geometry().descriptor_physical, 0x21000);
        assert_eq!(p.geometry().descriptor_linear, 0x11000);
        assert_eq!(io.calls, ["claim", "read", "pin", "read"]);
        unsafe { p.release_unstarted(&mut io) };
        assert_eq!(io.calls, ["claim", "read", "pin", "read", "unpin", "release"]);
    }

    #[test]
    fn invalid_arena_or_conflicting_owner_never_reads_or_pins() {
        let mut io = Mock { claim: false, ..Mock::default() };
        assert_eq!(prepare(&mut io, SLOT, 0x9f000).err(), Some(PrepareError::InvalidArena));
        assert!(io.calls.is_empty());
        assert_eq!(prepare(&mut io, SLOT, 0x10100).err(), Some(PrepareError::ClaimRefused));
        assert_eq!(io.calls, ["claim"]);
    }

    #[test]
    fn invalid_controller_or_failed_pin_returns_only_the_claim() {
        for first in [None, Some(PciSnapshot { command: PCI_MASTER, ..PCI }),
            Some(PciSnapshot { bar0: 0xf7ebf004, ..PCI }), Some(PciSnapshot { class_rev: 0x0c032001, ..PCI })]
        {
            let mut io = Mock { first, ..Mock::default() };
            assert_eq!(prepare(&mut io, SLOT, 0x10100).err(), Some(PrepareError::ControllerNotReady));
            assert_eq!(io.calls, ["claim", "read", "release"]);
        }
        let mut io = Mock { phys: None, ..Mock::default() };
        assert_eq!(prepare(&mut io, SLOT, 0x10100).err(), Some(PrepareError::PinRefused));
        assert_eq!(io.calls, ["claim", "read", "pin", "release"]);
    }

    #[test]
    fn drift_or_overflow_unpins_only_unpublished_memory() {
        let mut io = Mock { after: Some(PciSnapshot { bar0: 0xf7ec0000, ..PCI }), ..Mock::default() };
        assert_eq!(prepare(&mut io, SLOT, 0x10100).err(), Some(PrepareError::ConfigurationChanged));
        assert_eq!(io.calls, ["claim", "read", "pin", "read", "unpin", "release"]);
        let mut io = Mock { phys: Some(u32::MAX - 16), ..Mock::default() };
        assert_eq!(prepare(&mut io, SLOT, 0x10100).err(), Some(PrepareError::InvalidPhysicalGeometry));
        assert_eq!(io.calls, ["claim", "read", "pin", "unpin", "release"]);
    }
}
