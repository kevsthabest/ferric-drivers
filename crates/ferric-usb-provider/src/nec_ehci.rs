// SPDX-License-Identifier: GPL-2.0-only
//! SS 2000M provider. Only the separate nec-cold binary may write PCI.
#[cfg(all(feature = "nec-cold", any(feature = "nec-ehci-fixture", feature = "emulated-ehci-prepare")))]
compile_error!("NECCOLD cannot be combined with emulator features");
#[cfg(feature = "nec-cold")]
use ferric_usb_host::{nec_cold, ehci};
use super::*;
use super::super::{usbstand_fres_claim, usbstand_fres_release};
use ferric_usb_host::{ehci_bar::Claim, ehci_nec::{self, NecIo}};
#[cfg(not(feature = "nec-ehci-fixture"))]
use ferric_usb_host::{ehci_bar, ohci_idle};

const fn slot(f: u8) -> Slot {
    match Slot::bus0(12, f) { Some(s) => s, None => unreachable!() }
}
const BARS: [u32; 3] = [0xf7eb_f000, 0xfe00_1000, 0xfe00_0000];
const CLAIMS: [Claim; 5] = [
    Claim::Pci(slot(0)), Claim::Pci(slot(1)), Claim::Pci(slot(2)),
    Claim::Mmio { base: BARS[0], len: 4096 },
    Claim::Mmio { base: BARS[2], len: 8192 },
];

struct Native {
    pages: [EhciIo; 3],
    #[cfg(feature = "nec-cold")]
    provision: Option<nec_cold::Provision>,
    held: usize,
    retained: bool,
    refusal: u32,
    baseline: Option<[PciSnapshot; 3]>,
}

impl Native {
    fn new() -> Self {
        Self {
            pages: core::array::from_fn(|_| EhciIo {
                common: JemmPrepare::new(false), mapping: None,
            }),
            #[cfg(feature = "nec-cold")]
            provision: None,
            held: 0, retained: false, refusal: 4, baseline: None,
        }
    }

    fn unwind(&mut self) {
        if self.retained { return; }
        // EHCI mapped last. Keep every claim on uncertain page ownership.
        for page in self.pages.iter_mut().rev() {
            if let Some((_, addr, _)) = page.mapping {
                if unsafe { usbstand_ehci_unmap(addr) } != 1 {
                    self.retained = true;
                    return;
                }
                page.mapping = None;
            }
        }
        #[cfg(feature = "nec-cold")]
        if let Some(p) = self.provision.take() {
            if !p.restore(self) {
                self.retained = true;
                return;
            }
        }
        while self.held != 0 {
            let (kind, a, b) = CLAIMS[self.held - 1].fres_args();
            if unsafe { usbstand_fres_release(OWNER, kind, a, b) } != 0 {
                self.retained = true;
                return;
            }
            self.held -= 1;
        }
    }

    fn group(&mut self) -> Option<[PciSnapshot; 3]> {
        Some([self.read_pci(slot(0))?, self.read_pci(slot(1))?, self.read_pci(slot(2))?])
    }

    #[cfg(not(feature = "nec-ehci-fixture"))]
    fn validate_platform(&mut self) -> bool {
        // Already decoded by the platform. Never infer a free aperture from
        // a census, assign a BAR, wake a device or steal firmware ownership.
        if pci(slot(0), 0x0c) & 0x00ff_0000 != 0x0080_0000
            || (1..=2).any(|f| pci(slot(f), 0x0c) & 0x00ff_0000 != 0)
            || !(0..3).all(|f| in_d0(slot(f)))
            || !ehci_bar::decoded_windows_clear(|s, off| Some(pci(s, off)))
            || self.group() != self.baseline
        { return false; }
        for i in 0..2 {
            let page = &mut self.pages[i];
            let mut read = |off| page.read_mmio(BARS[i], off).unwrap_or(u32::MAX);
            if ohci_idle::check(&mut read).is_err() || read(0x10) != 0 { return false; }
        }
        self.group() == self.baseline
    }

    fn stable(&mut self) -> bool {
        #[cfg(feature = "nec-ehci-fixture")]
        { self.group() == self.baseline }
        #[cfg(not(feature = "nec-ehci-fixture"))]
        { self.validate_platform() }
    }
}

// PCI PM capability. Fail closed on a missing or malformed power witness.
#[cfg(not(feature = "nec-ehci-fixture"))]
fn pm_offset(s: Slot) -> Option<u8> {
    let status = pci(s, 4);
    if status == u32::MAX || status & (1 << 20) == 0 { return None; }
    let mut off = pci(s, 0x34) as u8;
    let mut seen = 0u64;
    while off != 0 {
        if !(0x40..=0xfc).contains(&off) || off & 3 != 0 || seen & (1 << (off / 4)) != 0 {
            return None;
        }
        seen |= 1 << (off / 4);
        let header = pci(s, off);
        if matches!(header as u8, 0 | 255) { return None; }
        if header as u8 == 1 { return (off <= 0xf8).then(|| off + 4); }
        off = (header >> 8) as u8;
    }
    None
}

#[cfg(not(feature = "nec-ehci-fixture"))]
fn in_d0(s: Slot) -> bool {
    pm_offset(s).is_some_and(|off| pci(s, off) & 3 == 0)
}

impl PrepareIo for Native {
    type Claim = ();
    type Pin = (u32, u32);
    fn claim_controller(&mut self, _: Slot) -> Option<()> { None }
    fn release_unstarted(&mut self, _: ()) {}
    fn read_pci(&mut self, s: Slot) -> Option<PciSnapshot> {
        if self.held != CLAIMS.len() || s.device() != 12 || s.function() > 2 { return None; }
        #[cfg(feature = "nec-ehci-fixture")]
        {
            let (id, class_rev) = if s.function() == 2 { (0x00e0_1033, 0x0c03_2002) }
                else { (0x0035_1033, 0x0c03_1041) };
            Some(PciSnapshot { id, class_rev, bar0: BARS[s.function() as usize], command: 2 })
        }
        #[cfg(not(feature = "nec-ehci-fixture"))]
        { self.pages[2].common.read_pci(s) }
    }
    fn pin_contiguous(&mut self, lin: u32, len: u32) -> Option<(Self::Pin, u32)> {
        if self.held != CLAIMS.len() || self.retained { return None; }
        self.pages[2].common.pin_contiguous(lin, len)
    }
    fn unpin_unpublished(&mut self, pin: Self::Pin) {
        self.pages[2].common.unpin_unpublished(pin);
        self.retained |= self.pages[2].common.retained;
    }
}

impl EhciPrepareIo for Native {
    fn read_mmio(&mut self, bar: u32, off: u32) -> Option<u32> {
        if self.held != CLAIMS.len() || self.retained || bar != BARS[2] { return None; }
        #[cfg(feature = "nec-ehci-fixture")]
        {
            match off {
                0 => Some(0x0095_0020), 4 => Some(0x2395), 8 => Some(2),
                12 => Some(0x1010), 32 | 40 | 96 => Some(0), 36 => Some(0x1000),
                _ => None,
            }
        }
        #[cfg(not(feature = "nec-ehci-fixture"))]
        { self.pages[2].read_mmio(bar, off) }
    }
    fn read_extended_pci(&mut self, _: Slot, _: u8) -> Option<u32> { None }
}

impl NecIo for Native {
    type Group = ();
    fn claim_group(&mut self) -> Option<()> {
        for claim in CLAIMS {
            let (kind, a, b) = claim.fres_args();
            match unsafe { usbstand_fres_claim(OWNER, kind, a, b) } {
                0 => self.held += 1,
                1..=3 => { self.unwind(); return None; }
                _ => { self.retained = true; return None; }
            }
        }
        #[cfg(feature = "nec-cold")]
        match nec_cold::provision(self) {
            Ok(p) => {
                self.baseline = Some(p.decoded);
                self.provision = Some(p);
            }
            Err(nec_cold::Failure::Refused) => {
                self.refusal = 2;
                self.unwind();
                return None;
            }
            Err(nec_cold::Failure::Retain) => {
                self.retained = true;
                return None;
            }
        }
        #[cfg(not(feature = "nec-cold"))]
        { self.baseline = self.group(); }
        match self.baseline.and_then(|p| ehci_nec::layout(p).ok()) {
            Some(ehci_nec::Layout::Cold) => self.refusal = 3,
            Some(ehci_nec::Layout::Decoded) if self.stable() => return Some(()),
            _ => self.refusal = 2,
        }
        self.unwind();
        None
    }
    fn release_group(&mut self, _: ()) { self.unwind(); }
}

// The isolated fixture deliberately blocks the last claim with another
// FD0B client. The subsequent success requires complete prefix rollback.
#[cfg(feature = "nec-ehci-fixture")]
fn contention_check() -> bool {
    const OTHER: u32 = 0xfd0e;
    unsafe {
        if usbstand_fres_register(OTHER) != 0 { return false; }
        if usbstand_fres_claim(OTHER, 6, BARS[1], 4096) != 0 { return false; }
        let mut probe = Native::new();
        if probe.claim_group().is_some() || probe.retained || probe.held != 0
            || probe.refusal != 4 { return false; }
        usbstand_fres_release(OTHER, 6, BARS[1], 4096) == 0
            && usbstand_fres_unregister(OTHER) == 0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_nec_ehci_once(arena: u32) -> u32 {
    if usbstand_can_unload() == 0 { return RETAINED; }
    #[cfg(feature = "nec-ehci-fixture")]
    if unsafe { usbstand_fw_cfg() } != u32::from_le_bytes(*b"QEMU") { return 5; }
    if unsafe { usbstand_fres_ready() } != FRES_READY { return 4; }
    #[cfg(feature = "nec-cold")]
    if !native_apertures_certified() { return 2; }
    match unsafe { usbstand_fres_register(OWNER) } {
        0 => (),
        1..=3 => return 4,
        _ => { unsafe { *RETAIN.0.get() = true; } return RETAINED; }
    }
    #[cfg(feature = "nec-ehci-fixture")]
    if !contention_check() {
        unsafe { *RETAIN.0.get() = true; }
        return RETAINED;
    }
    let mut io = Native::new();
    let result = match ehci_nec::prepare(&mut io, arena) {
        Ok(prepared) => {
            let stable = io.stable();
            #[cfg(feature = "nec-cold")]
            if stable {
                // Take boot-lifetime custody before the very first reset.
                // Neither a timeout nor success can drop the VDMAD pin.
                unsafe { *RETAIN.0.get() = true; }
                let Some(p) = io.provision.take() else { return RETAINED; };
                let Some((0xfe00_0000, base, true)) = io.pages[2].mapping else { return RETAINED; };
                let started = unsafe {
                    ehci::start_nec(&prepared, base, || {
                        io.stable() && p.enable_ehci(&mut io)
                    })
                };
                let mut active = p.decoded;
                active[2].command |= 4;
                if started && io.group() == Some(active) { return 0; }
                return RETAINED;
            }
            // No descriptor or reset has been published on the return path.
            unsafe { prepared.release_unstarted(&mut io) };
            if stable { 0 } else { 2 }
        }
        Err(Error::ClaimRefused) => io.refusal,
        Err(Error::PinRefused) => 4,
        Err(Error::InvalidArena | Error::InvalidPhysicalGeometry) => 1,
        Err(_) => 2,
    };
    if io.retained || io.held != 0 || unsafe { usbstand_fres_unregister(OWNER) } != 0 {
        unsafe { *RETAIN.0.get() = true; }
        RETAINED
    } else { result }
}

// No runtime reservation witness exists for this board yet. Keep the
// writer unreachable even if E820, IDs, and the PCI census all pass.
// This is not a DOS flag or an override; only a reviewed platform evidence
// provider should replace this refusal. Host transaction tests are separate.
#[cfg(feature = "nec-cold")]
fn native_apertures_certified() -> bool { false }

#[cfg(feature = "nec-cold")]
unsafe extern "C" {
    fn nec_pci16(address: u32, value: u32);
    fn nec_pci_bar(address: u32, value: u32);
}

#[cfg(feature = "nec-cold")]
fn selector(f: usize, off: u8) -> u32 {
    0x8000_6000 | ((f as u32) << 8) | u32::from(off)
}

#[cfg(feature = "nec-cold")]
impl nec_cold::ColdIo for Native {
    fn sample(&mut self) -> Option<[PciSnapshot; 3]> { self.group() }

    fn platform_clear(&mut self) -> bool {
        self.held == CLAIMS.len()
            && super::super::super::pci_bus0(0, 0, 0) == 0x1644_10b9
            && super::super::super::pci_bus0(7, 0, 0) == 0x1533_10b9
            && pci(slot(0), 0x0c) & 0x00ff_0000 == 0x0080_0000
            && (1..=2).all(|f| pci(slot(f), 0x0c) & 0x00ff_0000 == 0)
            && ehci_bar::cold_windows_clear(|s, off| Some(pci(s, off)))
    }

    fn power(&mut self, f: usize) -> Option<u8> {
        let s = slot(f as u8);
        let value = pci(s, pm_offset(s)?);
        (value != u32::MAX).then_some((value & 3) as u8)
    }

    fn wake(&mut self, f: usize) -> bool {
        let s = slot(f as u8);
        let Some(off) = pm_offset(s) else { return false; };
        let old = pci(s, off);
        if old == u32::MAX || old & 3 != 3 || f == 0 || pci(s, 4) & 7 != 0 { return false; }
        // Low word only. Do not acknowledge W1C PME_Status or PCI STATUS.
        unsafe { nec_pci16(selector(f, off), old & 0x7ffc); }
        super::super::usb_host_delay_ms(10);
        self.power(f) == Some(0)
    }

    fn bar(&mut self, f: usize, value: u32) {
        if (1..=2).contains(&f) && (value == 0 || value == BARS[f]) {
            unsafe { nec_pci_bar(selector(f, 0x10), value); }
        }
    }

    fn command(&mut self, f: usize, value: u16) {
        if f <= 2 && (value & 4 == 0 || f == 2) {
            unsafe { nec_pci16(selector(f, 4), u32::from(value)); }
        }
    }
}
