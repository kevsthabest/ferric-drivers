// SPDX-License-Identifier: GPL-2.0-only
//! Disposable QEMU-only EHCI prepare/release. Uses the existing FD07 broker
//! and VDMAD adapter; no PCI command write or controller activation is linked.

use super::{
    FRES_READY, JemmPrepare, OWNER, RETAIN, RETAINED, pci,
    usbstand_can_unload, usbstand_fres_ready, usbstand_fres_register,
    usbstand_fres_unregister,
};
use ferric_usb_host::{
    ehci_admission::{self, EhciPrepareIo, Error},
    ohci_admission::{PciSnapshot, PrepareIo, Slot},
};

unsafe extern "C" {
    fn usbstand_fw_cfg() -> u32;
    fn usbstand_ehci_reserve() -> u32;
    fn usbstand_ehci_commit(linear: u32, phys: u32) -> u32;
    fn usbstand_ehci_unmap(linear: u32) -> u32;
}

struct EhciIo {
    common: JemmPrepare,
    // Record the reservation before commit, so a rejected commit still
    // frees its virtual page before releasing exclusive controller custody.
    mapping: Option<(u32, u32, bool)>,
}

impl PrepareIo for EhciIo {
    type Claim = u32;
    type Pin = (u32, u32);

    fn claim_controller(&mut self, slot: Slot) -> Option<Self::Claim> {
        self.common.claim_controller(slot)
    }
    fn read_pci(&mut self, slot: Slot) -> Option<PciSnapshot> {
        self.common.read_pci(slot)
    }
    fn pin_contiguous(&mut self, lin: u32, len: u32) -> Option<(Self::Pin, u32)> {
        self.common.pin_contiguous(lin, len)
    }
    fn unpin_unpublished(&mut self, pin: Self::Pin) {
        self.common.unpin_unpublished(pin)
    }
    fn release_unstarted(&mut self, claim: Self::Claim) {
        if !self.common.retained {
            if let Some((_, linear, _)) = self.mapping {
                if unsafe { usbstand_ehci_unmap(linear) } != 1 {
                    self.common.retained = true;
                    return;
                }
                self.mapping = None;
            }
            self.common.release_unstarted(claim);
        }
    }
}

impl EhciPrepareIo for EhciIo {
    fn read_mmio(&mut self, bar: u32, offset: u32) -> Option<u32> {
        if offset & 3 != 0 || offset > 4092 {
            return None;
        }
        if self.mapping.is_none() {
            let linear = unsafe { usbstand_ehci_reserve() };
            if matches!(linear, 0 | u32::MAX) {
                return None;
            }
            self.mapping = Some((bar, linear, false));
            if linear & 4095 != 0 || linear.checked_add(4095).is_none()
                || unsafe { usbstand_ehci_commit(linear, bar) } == 0
            {
                return None;
            }
            self.mapping = Some((bar, linear, true));
        }
        let (mapped_bar, linear, committed) = self.mapping?;
        if !committed || bar != mapped_bar {
            return None;
        }
        Some(unsafe { core::ptr::read_volatile((linear + offset) as *const u32) })
    }

    fn read_extended_pci(&mut self, slot: Slot, offset: u8) -> Option<u32> {
        (offset >= 0x40 && offset & 3 == 0).then(|| pci(slot, offset))
    }
}

// This is a uniquely addressed, already configured bus-0 alternative to
// the OHCI fixture. Leave ordinary USBHOST's enumeration binary untouched.
fn unique_ehci() -> Option<Slot> {
    const EHCI_CLASS: u32 = 0x0c0320;
    let mut selected = None;
    for device in 0..32 {
        let first = Slot::bus0(device, 0)?;
        if matches!(pci(first, 0) as u16, 0 | u16::MAX) {
            continue;
        }
        let header = pci(first, 0x0c);
        let funcs = if header != u32::MAX && header & (1 << 23) != 0 { 8 } else { 1 };
        for function in 0..funcs {
            let slot = Slot::bus0(device, function)?;
            if matches!(pci(slot, 0) as u16, 0 | u16::MAX) || pci(slot, 8) >> 8 != EHCI_CLASS {
                continue;
            }
            if selected.replace(slot).is_some() {
                return None;
            }
        }
    }
    selected
}

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_ehci_prepare_once(arena_linear: u32) -> u32 {
    if usbstand_can_unload() == 0 { return RETAINED; }
    // A physical target cannot use this fixture. Also refuse other PCI
    // identities including a DynaBook's NEC 1033:00e0 controller.
    if unsafe { usbstand_fw_cfg() } != u32::from_le_bytes(*b"QEMU") { return 5; }
    if unsafe { usbstand_fres_ready() } != FRES_READY { return 4; }
    let Some(slot) = unique_ehci() else { return 3; };
    if pci(slot, 0) != 0x24cd8086 { return 2; }
    if unsafe { usbstand_fres_register(OWNER) } != 0 { return 4; }
    let mut io = EhciIo {
        common: JemmPrepare { retained: false },
        mapping: None,
    };
    let status = match ehci_admission::prepare(&mut io, slot, arena_linear) {
        Ok(prepared) => {
            unsafe { prepared.release_unstarted(&mut io) };
            0
        }
        Err(Error::InvalidArena | Error::InvalidPhysicalGeometry) => 1,
        Err(Error::ClaimRefused | Error::PinRefused) => 4,
        Err(_) => 2,
    };
    if !io.common.retained {
        io.common.retained |= unsafe { usbstand_fres_unregister(OWNER) } != 0;
    }
    if io.common.retained {
        unsafe { *RETAIN.0.get() = true; }
        RETAINED
    } else {
        status
    }
}

#[cfg(feature = "emulated-ehci-run")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_ehci_run_once(arena_linear: u32) -> u32 {
    run(arena_linear, false)
}

#[cfg(feature = "emulated-ehci-fat")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_ehci_mount_once(arena_linear: u32) -> u32 {
    run(arena_linear, true)
}

#[cfg(feature = "emulated-ehci-run")]
fn run(arena_linear: u32, mount: bool) -> u32 {
    use ferric_usb_host::{ehci, ohci_admission::ARENA_BYTES};

    unsafe extern "C" {
        fn usbstand_set_command(selector: u32, command: u32);
    }

    if usbstand_can_unload() == 0 { return RETAINED; }
    if unsafe { usbstand_fw_cfg() } != u32::from_le_bytes(*b"QEMU") { return 5; }
    if unsafe { usbstand_fres_ready() } != FRES_READY { return 4; }
    let Some(slot) = unique_ehci() else { return 3; };
    let mut io = EhciIo { common: JemmPrepare { retained: false }, mapping: None };
    let Some(initial) = io.read_pci(slot) else { return 2; };
    if initial.id != 0x24cd8086 { return 2; }
    if unsafe { usbstand_fres_register(OWNER) } != 0 { return 4; }
    let prepared = match ehci_admission::prepare(&mut io, slot, arena_linear) {
        Ok(prepared) => prepared,
        Err(err) => {
            if !io.common.retained {
                io.common.retained |= unsafe { usbstand_fres_unregister(OWNER) } != 0;
            }
            if io.common.retained {
                unsafe { *RETAIN.0.get() = true; }
                return RETAINED;
            }
            return match err {
                Error::InvalidArena | Error::InvalidPhysicalGeometry => 1,
                Error::ClaimRefused | Error::PinRefused => 4,
                _ => 2,
            };
        }
    };
    let Some((bar, linear, true)) = io.mapping else {
        unsafe { *RETAIN.0.get() = true; }
        return RETAINED;
    };
    if bar != prepared.bar() || io.read_pci(slot) != Some(initial) {
        unsafe { *RETAIN.0.get() = true; }
        return RETAINED;
    }
    // Beyond here hardware can have seen a queue pointer. Even a clean
    // controller stop is not a write-drain witness: retain until power-off.
    unsafe { *RETAIN.0.get() = true; }
    let selector = 0x8000_0004 | (u32::from(slot.device()) << 11) | (u32::from(slot.function()) << 8);
    let enabled = PciSnapshot { command: initial.command | 4, ..initial };
    let mut attempted = false;
    let mut sector = [0u8; 512];
    let started = unsafe {
        ehci::emulated_start(&prepared, linear, || {
            if io.read_pci(slot) != Some(initial) { return false; }
            attempted = true;
            usbstand_set_command(selector, u32::from(enabled.command));
            io.read_pci(slot) == Some(enabled)
        })
    };
    #[cfg(feature = "emulated-ehci-fat")]
    if mount && started && io.read_pci(slot) == Some(enabled)
        && unsafe { ferric_usb_host::ohci::gate1_usb_msc_bpb(0) } & 1 != 0
    {
        unsafe { *BLOCK.0.get() = Some(Block { slot, enabled, arena_linear }); }
        return 0;
    }
    let ok = !mount && started && unsafe { ehci::emulated_read_seed(&mut sector) };
    if !attempted { return RETAINED; }
    let Some(current) = io.read_pci(slot) else { return RETAINED; };
    if current.id != enabled.id || current.bar0 != enabled.bar0
        || current.class_rev != enabled.class_rev || current.command == u16::MAX
    {
        return RETAINED;
    }
    let stopped = current.command == enabled.command && unsafe { ehci::emulated_halt() };
    unsafe { usbstand_set_command(selector, u32::from(initial.command)) };
    if !ok || !stopped || io.read_pci(slot) != Some(initial) { return RETAINED; }
    let target = arena_linear + ARENA_BYTES - 512;
    unsafe { core::ptr::copy_nonoverlapping(sector.as_ptr(), target as *mut u8, sector.len()); }
    0
}

#[cfg(feature = "emulated-ehci-fat")]
#[derive(Clone, Copy)]
struct Block {
    slot: Slot,
    enabled: PciSnapshot,
    arena_linear: u32,
}
#[cfg(feature = "emulated-ehci-fat")]
struct BlockState(core::cell::UnsafeCell<Option<Block>>);
// Only the interrupt-masked Jemm dispatch can enter the fixture.
#[cfg(feature = "emulated-ehci-fat")]
unsafe impl Sync for BlockState {}
#[cfg(feature = "emulated-ehci-fat")]
static BLOCK: BlockState = BlockState(core::cell::UnsafeCell::new(None));

#[cfg(feature = "emulated-ehci-fat")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_ehci_block(verb: u32, lba: u32, ptr: u32) -> u32 {
    use ferric_usb_host::{ohci, ohci_admission::ARENA_BYTES};
    let Some(state) = (unsafe { *BLOCK.0.get() }) else { return 0; };
    if (JemmPrepare { retained: true }).read_pci(state.slot) != Some(state.enabled) {
        unsafe { *BLOCK.0.get() = None; }
        return 0;
    }
    let len = match verb {
        0x15 => 33,
        0x16 => 512,
        0x1a => return unsafe { ohci::gate1_usb_msc_media_check() },
        _ => return 0,
    };
    let Some(end) = ptr.checked_add(len) else { return 0; };
    if ptr < 0x500 || end > 0xa0000
        || (ptr < state.arena_linear + ARENA_BYTES && end > state.arena_linear)
    { return 0; }
    match verb {
        0x15 => unsafe { ohci::gate1_usb_msc_bpb(ptr) },
        0x16 => unsafe { ohci::gate1_usb_msc_read_sec(lba, ptr) },
        _ => 0,
    }
}
