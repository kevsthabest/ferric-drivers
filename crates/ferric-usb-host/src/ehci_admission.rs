// SPDX-License-Identifier: GPL-2.0-only
//! Read-only admission for a standalone EHCI owner, not controller start.
//! Unlike the integrated recon, this does not assign a BAR, wake PCI power,
//! take a firmware semaphore, enable mastering, or alter companion routing.

use crate::ohci_admission::{ARENA_BYTES, PciSnapshot, PrepareIo, Slot};
use ferric_ehci::{
    caps::{HccParams, HcsParams},
    regs::{cap, legacysup, op, usbcmd, usbsts},
};

const EHCI_CLASS: u32 = 0x0c0320;
const PCI_MEM_ONLY: u16 = 0x0002;
const PCI_DMA_OR_MEM: u16 = 0x0006;
const PAGE: u32 = 4096;

/// The adapter supplies uncached reads of this exact, already decoded BAR.
/// Read methods must not program hardware or silently assign its BAR. The
/// adapter retains ownership if an unpublished resource rollback fails.
pub trait EhciPrepareIo: PrepareIo {
    fn read_mmio(&mut self, bar: u32, offset: u32) -> Option<u32>;
    fn read_extended_pci(&mut self, slot: Slot, offset: u8) -> Option<u32>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DmaGeometry {
    linear: u32,
    physical: u32,
}

impl DmaGeometry {
    /// Two contiguous pages starting at these addresses: one for QHs/qTDs
    /// and a full page of transfer buffers after it. No page is published
    /// to hardware during admission.
    pub fn linear(self) -> u32 {
        self.linear
    }
    pub fn physical(self) -> u32 {
        self.physical
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidArena,
    ClaimRefused,
    ControllerNotReady,
    RegistersUnavailable,
    InvalidCapabilities,
    FirmwareOwnership,
    ControllerActive,
    PinRefused,
    InvalidPhysicalGeometry,
    StateChanged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Controller {
    bar: u32,
    op_offset: u32,
    hcs: u32,
    hcc: u32,
    cmd: u32,
    legacy_offset: Option<u8>,
}

#[must_use = "retain or explicitly return the unpublished resources"]
pub struct Prepared<Claim, Pin> {
    slot: Slot,
    controller: Controller,
    dma: DmaGeometry,
    claim: Claim,
    pin: Pin,
}

impl<Claim, Pin> Prepared<Claim, Pin> {
    pub fn slot(&self) -> Slot {
        self.slot
    }
    pub fn bar(&self) -> u32 {
        self.controller.bar
    }
    pub fn operational_offset(&self) -> u32 {
        self.controller.op_offset
    }
    pub fn geometry(&self) -> DmaGeometry {
        self.dma
    }
    pub fn port_count(&self) -> u8 {
        HcsParams::from_raw(self.controller.hcs).n_ports()
    }

    #[cfg(feature = "emulated-ehci-run")]
    pub(crate) fn capability_parameters(&self) -> (u32, u32) {
        (self.controller.hcs, self.controller.hcc)
    }

    /// # Safety
    /// The caller must not have enabled bus mastering, started a schedule,
    /// or exposed any part of the arena to the controller.
    pub unsafe fn release_unstarted(self, io: &mut impl EhciPrepareIo<Claim = Claim, Pin = Pin>) {
        io.unpin_unpublished(self.pin);
        io.release_unstarted(self.claim);
    }
}

fn pci_ready(p: PciSnapshot) -> bool {
    !matches!(p.id as u16, 0 | u16::MAX)
        && !matches!((p.id >> 16) as u16, 0 | u16::MAX)
        && p.class_rev >> 8 == EHCI_CLASS
        && p.bar0 != 0
        && p.bar0 & (PAGE - 1) == 0
        && p.command != u16::MAX
        && p.command & PCI_DMA_OR_MEM == PCI_MEM_ONLY
}

pub(crate) fn read_valid(value: Option<u32>) -> Result<u32, Error> {
    value.filter(|&v| v != u32::MAX).ok_or(Error::RegistersUnavailable)
}

fn legacy(
    io: &mut impl EhciPrepareIo,
    slot: Slot,
    mut off: u8,
) -> Result<Option<u8>, Error> {
    let mut seen = 0u64;
    let mut legacy = None;
    while off != 0 {
        if off < 0x40 || off & 3 != 0 || seen & (1 << (off / 4)) != 0 {
            return Err(Error::InvalidCapabilities);
        }
        seen |= 1 << (off / 4);
        let header = read_valid(io.read_extended_pci(slot, off))?;
        if matches!(header as u8, 0 | u8::MAX) {
            return Err(Error::InvalidCapabilities);
        }
        if header as u8 == legacysup::CAP_ID {
            if off > 0xf8 || legacy.replace(off).is_some() {
                return Err(Error::InvalidCapabilities);
            }
            if header & (legacysup::BIOS_SEMAPHORE | legacysup::OS_SEMAPHORE) != 0
                || read_valid(io.read_extended_pci(slot, off + 4))? & 0xffff != 0
            {
                return Err(Error::FirmwareOwnership);
            }
        }
        off = (header >> 8) as u8;
    }
    Ok(legacy)
}

fn inspect(
    io: &mut impl EhciPrepareIo,
    slot: Slot,
    p: PciSnapshot,
) -> Result<Controller, Error> {
    let bar = p.bar0;
    let cap0 = read_valid(io.read_mmio(bar, cap::CAPLENGTH))?;
    let op_offset = cap0 & 0xff;
    if op_offset < 0x10 || op_offset & 3 != 0 || !matches!(cap0 >> 16, 0x100 | 0x110) {
        return Err(Error::InvalidCapabilities);
    }
    let hcs = read_valid(io.read_mmio(bar, cap::HCSPARAMS))?;
    let hcc = read_valid(io.read_mmio(bar, cap::HCCPARAMS))?;
    let n_ports = u32::from(HcsParams::from_raw(hcs).n_ports());
    if n_ports == 0 || op_offset + op::PORTSC + n_ports * 4 > PAGE {
        return Err(Error::InvalidCapabilities);
    }
    let legacy_offset = legacy(io, slot, HccParams::from_raw(hcc).eecp())?;
    let cmd = check_idle(io, bar, op_offset)?;
    Ok(Controller { bar, op_offset, hcs, hcc, cmd, legacy_offset })
}

pub(crate) fn check_idle(io: &mut impl EhciPrepareIo, bar: u32, op_offset: u32) -> Result<u32, Error> {
    let cmd = read_valid(io.read_mmio(bar, op_offset + op::USBCMD))?;
    let status = read_valid(io.read_mmio(bar, op_offset + op::USBSTS))?;
    let irq = read_valid(io.read_mmio(bar, op_offset + op::USBINTR))?;
    let route = read_valid(io.read_mmio(bar, op_offset + op::CONFIGFLAG))?;
    let busy_cmd = usbcmd::RUN | usbcmd::HCRESET | usbcmd::LIGHT_RESET
        | usbcmd::PSE | usbcmd::ASE | usbcmd::IAA_DOORBELL;
    let busy_sts = usbsts::HOST_ERROR | usbsts::ASYNC_STATUS | usbsts::PERIODIC_STATUS;
    if cmd & busy_cmd != 0 || status & (busy_sts | usbsts::HCHALTED) != usbsts::HCHALTED
        || irq != 0 || route != 0
    {
        return Err(Error::ControllerActive);
    }
    Ok(cmd)
}

pub(crate) fn geometry(lin: u32, phys: u32) -> Option<DmaGeometry> {
    if phys == 0 || (lin ^ phys) & (PAGE - 1) != 0 {
        return None;
    }
    let end = phys.checked_add(ARENA_BYTES)?;
    let aligned = phys.checked_add(PAGE - 1)? & !(PAGE - 1);
    if aligned.checked_add(PAGE * 2)? > end {
        return None;
    }
    Some(DmaGeometry { linear: lin.checked_add(aligned - phys)?, physical: aligned })
}

pub fn prepare<P: EhciPrepareIo>(
    io: &mut P,
    slot: Slot,
    arena: u32,
) -> Result<Prepared<P::Claim, P::Pin>, Error> {
    if arena < 0x500 || arena & 15 != 0 || arena.checked_add(ARENA_BYTES).is_none_or(|end| end > 0xa0000) {
        return Err(Error::InvalidArena);
    }
    let claim = io.claim_controller(slot).ok_or(Error::ClaimRefused)?;
    let check = (|| {
        let p = io.read_pci(slot).filter(|&p| pci_ready(p)).ok_or(Error::ControllerNotReady)?;
        Ok((p, inspect(io, slot, p)?))
    })();
    let (p, controller) = match check {
        Ok(state) => state,
        Err(error) => {
            io.release_unstarted(claim);
            return Err(error);
        }
    };
    let Some((pin, phys)) = io.pin_contiguous(arena, ARENA_BYTES) else {
        io.release_unstarted(claim);
        return Err(Error::PinRefused);
    };
    let rollback = |io: &mut P, pin, claim, error| {
        io.unpin_unpublished(pin);
        io.release_unstarted(claim);
        Err(error)
    };
    let Some(dma) = geometry(arena, phys) else {
        return rollback(io, pin, claim, Error::InvalidPhysicalGeometry);
    };
    if io.read_pci(slot) != Some(p) || inspect(io, slot, p) != Ok(controller)
        || io.read_pci(slot) != Some(p)
    {
        return rollback(io, pin, claim, Error::StateChanged);
    }
    Ok(Prepared { slot, controller, dma, claim, pin })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const SLOT: Slot = match Slot::bus0(4, 0) {
        Some(slot) => slot,
        None => panic!("fixture BDF"),
    };
    const BAR: u32 = 0xfebf0000;
    const ARENA: u32 = 0x10100;
    // Cold QEMU usb-ehci (8086:24CD), with a fixture BAR and memory
    // decode but BME off. scripts/test-ehci-admission-qtest.py obtains
    // a fresh emulator sample for this same test.
    const QEMU_PCI: PciSnapshot = PciSnapshot {
        id: 0x24cd_8086, class_rev: 0x0c03_2000, bar0: BAR, command: 2,
    };
    const QEMU_MMIO: [u32; 7] = [0x0100_0020, 6, 0x6880, 0x0008_0000, 0x1000, 0, 0];

    struct Mock {
        pci: PciSnapshot,
        after_pci: Option<PciSnapshot>,
        mmio: [u32; 7],
        after_status: Option<u32>,
        legacy: [(u8, u32); 3],
        claimed: bool,
        phys: Option<u32>,
        pinned: bool,
        calls: Vec<&'static str>,
    }

    impl Default for Mock {
        fn default() -> Self {
            Self {
                pci: QEMU_PCI, after_pci: None, mmio: QEMU_MMIO, after_status: None,
                legacy: [(0, 0); 3], claimed: true, phys: Some(0x20100), pinned: false, calls: Vec::new(),
            }
        }
    }

    impl PrepareIo for Mock {
        type Claim = u32;
        type Pin = u32;
        fn claim_controller(&mut self, slot: Slot) -> Option<u32> {
            assert_eq!(slot, SLOT);
            self.calls.push("claim");
            self.claimed.then_some(11)
        }
        fn read_pci(&mut self, slot: Slot) -> Option<PciSnapshot> {
            assert_eq!(slot, SLOT);
            self.calls.push("pci");
            Some(if self.pinned { self.after_pci.unwrap_or(self.pci) } else { self.pci })
        }
        fn pin_contiguous(&mut self, linear: u32, len: u32) -> Option<(u32, u32)> {
            assert_eq!((linear, len), (ARENA, ARENA_BYTES));
            self.calls.push("pin");
            self.pinned = self.phys.is_some();
            self.phys.map(|p| (22, p))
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
    impl EhciPrepareIo for Mock {
        fn read_mmio(&mut self, bar: u32, offset: u32) -> Option<u32> {
            assert_eq!(bar, self.pci.bar0);
            self.calls.push("mmio");
            let offsets = [0, 4, 8, 0x20, 0x24, 0x28, 0x60];
            let i = offsets.iter().position(|&off| off == offset)?;
            Some(if self.pinned && i == 4 { self.after_status.unwrap_or(self.mmio[i]) } else { self.mmio[i] })
        }
        fn read_extended_pci(&mut self, slot: Slot, offset: u8) -> Option<u32> {
            assert_eq!(slot, SLOT);
            self.calls.push("ext");
            self.legacy.iter().find(|&&(off, _)| off == offset).map(|&(_, value)| value)
        }
    }

    #[test]
    fn cold_qemu_admits_with_bus_master_off() {
        let mut io = Mock::default();
        if let Ok(sample) = std::env::var("FERRIC_EHCI_QTEST_SAMPLE") {
            let words: Vec<_> = sample.split_whitespace()
                .map(|x| u32::from_str_radix(x, 16).unwrap()).collect();
            assert_eq!(words.len(), 11, "unexpected emulator trace shape");
            io.pci = PciSnapshot { id: words[0], class_rev: words[1], bar0: words[2], command: words[3] as u16 };
            io.mmio.copy_from_slice(&words[4..]);
        }
        let p = prepare(&mut io, SLOT, ARENA).ok().unwrap();
        assert_eq!(p.slot(), SLOT);
        assert_eq!(p.bar(), BAR);
        assert_eq!(p.operational_offset(), 0x20);
        assert_eq!(p.port_count(), 6);
        assert_eq!(p.geometry().physical(), 0x21000);
        assert_eq!(p.geometry().linear(), 0x11000);
        assert_eq!(&io.calls[..2], &["claim", "pci"]);
        assert_eq!(io.calls.iter().filter(|&&c| c == "pin").count(), 1);
        assert_eq!(io.calls.iter().filter(|&&c| c == "mmio").count(), 14);
        assert!(!io.calls.contains(&"release"));
        unsafe { p.release_unstarted(&mut io) };
        assert!(io.calls.ends_with(&["unpin", "release"]));
    }

    #[test]
    fn invalid_range_or_ownership_refuses_before_reads() {
        let mut io = Mock { claimed: false, ..Mock::default() };
        assert_eq!(prepare(&mut io, SLOT, 0x9f000).err(), Some(Error::InvalidArena));
        assert!(io.calls.is_empty());
        assert_eq!(prepare(&mut io, SLOT, ARENA).err(), Some(Error::ClaimRefused));
        assert_eq!(io.calls, ["claim"]);
    }

    #[test]
    fn refuses_unassigned_malformed_or_active_pci_before_mmio() {
        for pci in [
            PciSnapshot { bar0: 0, ..QEMU_PCI },
            PciSnapshot { bar0: BAR | 4, ..QEMU_PCI },
            PciSnapshot { command: 6, ..QEMU_PCI },
            PciSnapshot { command: 0, ..QEMU_PCI },
            PciSnapshot { class_rev: 0x0c031000, ..QEMU_PCI },
        ] {
            let mut io = Mock { pci, ..Mock::default() };
            assert_eq!(prepare(&mut io, SLOT, ARENA).err(), Some(Error::ControllerNotReady));
            assert_eq!(io.calls, ["claim", "pci", "release"]);
        }
    }

    #[test]
    fn refuses_active_faulted_resetting_or_unavailable_controller() {
        for (index, value, error) in [
            (0, u32::MAX, Error::RegistersUnavailable),
            (0, 0x0100_0023, Error::InvalidCapabilities),
            (1, 0, Error::InvalidCapabilities),
            (3, usbcmd::RUN, Error::ControllerActive),
            (3, usbcmd::HCRESET, Error::ControllerActive),
            (3, usbcmd::ASE, Error::ControllerActive),
            (4, usbsts::HCHALTED | usbsts::ASYNC_STATUS, Error::ControllerActive),
            (4, usbsts::HCHALTED | usbsts::HOST_ERROR, Error::ControllerActive),
            (4, 0, Error::ControllerActive),
            (5, 1, Error::ControllerActive),
            (6, 1, Error::ControllerActive),
        ] {
            let mut io = Mock::default();
            io.mmio[index] = value;
            assert_eq!(prepare(&mut io, SLOT, ARENA).err(), Some(error));
            assert!(!io.calls.contains(&"pin"));
            assert!(io.calls.ends_with(&["release"]));
        }
    }

    #[test]
    fn rejects_firmware_ownership_stale_os_and_ambiguous_legacy_chain() {
        for (entries, error) in [
            ([(0x40, 0x01 | legacysup::BIOS_SEMAPHORE), (0x44, 0), (0, 0)], Error::FirmwareOwnership),
            ([(0x40, 0x01 | legacysup::OS_SEMAPHORE), (0x44, 0), (0, 0)], Error::FirmwareOwnership),
            ([(0x40, 0x01), (0x44, 1), (0, 0)], Error::FirmwareOwnership),
            ([(0x40, 0x4001), (0x44, 0), (0, 0)], Error::InvalidCapabilities),
            ([(0x40, 0x4101), (0x44, 0), (0, 0)], Error::InvalidCapabilities),
            ([(0x40, 0xfc01), (0x44, 0), (0xfc, 1)], Error::InvalidCapabilities),
        ] {
            let mut io = Mock { legacy: entries, ..Mock::default() };
            io.mmio[2] |= 0x0040_0000;
            assert_eq!(prepare(&mut io, SLOT, ARENA).err(), Some(error));
            assert!(!io.calls.contains(&"pin"));
        }
        let mut io = Mock { legacy: [(0x40, 1), (0x44, 0x8000_0000), (0, 0)], ..Mock::default() };
        io.mmio[2] |= 0x0040_0000;
        let ready = prepare(&mut io, SLOT, ARENA).ok().unwrap();
        unsafe { ready.release_unstarted(&mut io) };
    }

    #[test]
    fn drift_or_bad_alignment_releases_only_unpublished_memory() {
        for (mut io, expected) in [
            (Mock { after_pci: Some(PciSnapshot { command: 6, ..QEMU_PCI }), ..Mock::default() }, Error::StateChanged),
            (Mock { after_status: Some(0), ..Mock::default() }, Error::StateChanged),
            (Mock { phys: Some(0x20200), ..Mock::default() }, Error::InvalidPhysicalGeometry),
            (Mock { phys: Some(0xffff_f100), ..Mock::default() }, Error::InvalidPhysicalGeometry),
        ] {
            assert_eq!(prepare(&mut io, SLOT, ARENA).err(), Some(expected));
            assert!(io.calls.ends_with(&["unpin", "release"]));
        }
        let mut io = Mock { phys: None, ..Mock::default() };
        assert_eq!(prepare(&mut io, SLOT, ARENA).err(), Some(Error::PinRefused));
        assert!(io.calls.ends_with(&["pin", "release"]));
    }
}
