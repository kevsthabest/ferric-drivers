// SPDX-License-Identifier: GPL-2.0-only
//! Prepare and release the standalone OHCI resources without activating USB.

use core::cell::UnsafeCell;
use ferric_usb_host::ohci_admission::{self, PciSnapshot, PrepareError, PrepareIo, Slot};

const OWNER: u32 = 0xfd0c;
const FRES_READY: u32 = 0x0001_0000;
const PCI_RESOURCE: u32 = 1;
const RETAINED: u32 = 7;

unsafe extern "C" {
    fn usbstand_fres_ready() -> u32;
    fn usbstand_fres_register(owner: u32) -> u32;
    fn usbstand_fres_unregister(owner: u32) -> u32;
    fn usbstand_fres_claim(owner: u32, kind: u32, a: u32, b: u32) -> u32;
    fn usbstand_fres_release(owner: u32, kind: u32, a: u32, b: u32) -> u32;
}

// IF=0 and a single Jemm CPU at all calls. Keep a permanent unload
// interlock if rolling back even unpublished resources was ambiguous.
struct Flag(UnsafeCell<bool>);
unsafe impl Sync for Flag {}
static RETAIN: Flag = Flag(UnsafeCell::new(false));

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_can_unload() -> u32 {
    u32::from(!unsafe { *RETAIN.0.get() })
}

fn pci(slot: Slot, off: u8) -> u32 {
    super::pci_bus0(slot.device(), slot.function(), off)
}

fn unique_ohci() -> Option<Slot> {
    let mut selected = None;
    for device in 0..32 {
        let id = super::pci_bus0(device, 0, 0);
        if matches!(id as u16, 0 | u16::MAX) { continue; }
        let header = super::pci_bus0(device, 0, 0x0c);
        let funcs = if header != u32::MAX && header & (1 << 23) != 0 { 8 } else { 1 };
        for function in 0..funcs {
            let slot = Slot::bus0(device, function)?;
            if matches!(pci(slot, 0) as u16, 0 | u16::MAX) || pci(slot, 8) >> 8 != 0x0c0310 {
                continue;
            }
            if selected.is_some() { return None; }
            selected = Some(slot);
        }
    }
    selected
}

struct JemmPrepare {
    retained: bool,
}

impl PrepareIo for JemmPrepare {
    type Claim = u32;
    type Pin = (u32, u32);

    fn claim_controller(&mut self, slot: Slot) -> Option<Self::Claim> {
        let bdf = (u32::from(slot.device()) << 3) | u32::from(slot.function());
        (unsafe { usbstand_fres_claim(OWNER, PCI_RESOURCE, bdf, 0) } == 0).then_some(bdf)
    }

    fn read_pci(&mut self, slot: Slot) -> Option<PciSnapshot> {
        let snapshot = PciSnapshot {
            id: pci(slot, 0), class_rev: pci(slot, 8), bar0: pci(slot, 0x10),
            command: pci(slot, 4) as u16,
        };
        (snapshot.id != u32::MAX).then_some(snapshot)
    }

    fn pin_contiguous(&mut self, lin: u32, len: u32) -> Option<(Self::Pin, u32)> {
        let physical: u32;
        let failed: u32;
        unsafe {
            core::arch::asm!(
                "push esi", "mov esi, eax", "int 0x20", ".word 1, 4",
                "sbb eax, eax", "pop esi",
                inlateout("eax") lin => failed,
                inlateout("ecx") len => _,
                inlateout("edx") 0u32 => physical,
            );
        }
        (failed == 0).then_some(((lin, len), physical))
    }

    fn unpin_unpublished(&mut self, (lin, len): Self::Pin) {
        let failed: u32;
        unsafe {
            core::arch::asm!(
                "push esi", "mov esi, eax", "int 0x20", ".word 2, 4",
                "sbb eax, eax", "pop esi",
                inlateout("eax") lin => failed,
                inlateout("ecx") len => _,
                inlateout("edx") 1u32 => _,
            );
        }
        self.retained |= failed != 0;
    }

    fn release_unstarted(&mut self, claim: Self::Claim) {
        if !self.retained {
            self.retained |= unsafe { usbstand_fres_release(OWNER, PCI_RESOURCE, claim, 0) } != 0;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_prepare_once(arena_linear: u32) -> u32 {
    if usbstand_can_unload() == 0 { return RETAINED; }
    // The pinned preview broker is identified and queried by the stub.
    if unsafe { usbstand_fres_ready() } != FRES_READY { return 4; }
    let Some(slot) = unique_ohci() else { return 3; };
    if unsafe { usbstand_fres_register(OWNER) } != 0 { return 4; }
    let mut io = JemmPrepare { retained: false };
    let status = match ohci_admission::prepare(&mut io, slot, arena_linear) {
        Ok(prepared) => {
            // This path cannot publish descriptors or enable mastering.
            unsafe { prepared.release_unstarted(&mut io) };
            0
        }
        Err(PrepareError::InvalidArena | PrepareError::InvalidPhysicalGeometry) => 1,
        Err(PrepareError::ControllerNotReady | PrepareError::ConfigurationChanged) => 2,
        Err(PrepareError::ClaimRefused | PrepareError::PinRefused) => 4,
    };
    if !io.retained {
        io.retained |= unsafe { usbstand_fres_unregister(OWNER) } != 0;
    }
    if io.retained {
        unsafe { *RETAIN.0.get() = true; }
        RETAINED
    } else {
        status
    }
}
