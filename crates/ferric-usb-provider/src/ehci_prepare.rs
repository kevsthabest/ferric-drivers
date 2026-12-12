// SPDX-License-Identifier: GPL-2.0-only
//! Shared EHCI mapping, with separate native and QEMU entries. Uses the existing FD0B broker
//! and VDMAD adapter; no PCI command write or controller activation is linked.

#[cfg(feature = "emulated-ehci-prepare")]
use ferric_usb_host::ehci_admission;
#[cfg(any(feature = "emulated-ehci-prepare", not(feature = "nec-ehci-fixture")))]
use super::pci;
use super::{
    FRES_READY, JemmPrepare, OWNER, RETAIN, RETAINED,
    usbstand_can_unload, usbstand_fres_ready, usbstand_fres_register,
    usbstand_fres_unregister,
};
use ferric_usb_host::{
    ehci_admission::{EhciPrepareIo, Error},
    ohci_admission::{PciSnapshot, PrepareIo, Slot},
};

unsafe extern "C" {
    #[cfg(any(feature = "emulated-ehci-prepare", feature = "nec-ehci-fixture"))]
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
        (offset >= 0x40 && offset & 3 == 0).then(|| super::pci(slot, offset))
    }
}

// This is a uniquely addressed, already configured bus-0 alternative to
// the OHCI fixture. Leave ordinary USBHOST's enumeration binary untouched.
#[cfg(feature = "emulated-ehci-prepare")]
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

#[cfg(feature = "ss2000m-ehci")]
#[path = "nec_ehci.rs"]
mod nec;

#[cfg(feature = "emulated-ehci-prepare")]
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

#[cfg(feature = "emulated-ehci-shared")]
struct Companion {
    slot: Slot,
    initial: PciSnapshot,
    enabled: PciSnapshot,
    io: EhciIo,
    base: u32,
    prepared: ferric_usb_host::ohci_admission::Prepared<u32, (u32, u32)>,
}
#[cfg(feature = "emulated-ehci-shared")]
impl Companion {
    fn admit(slot: Slot, initial: PciSnapshot, arena: u32) -> Option<Self> {
        let mut io = EhciIo { common: JemmPrepare { retained: false }, mapping: None };
        let prepared = ferric_usb_host::ohci_admission::prepare(&mut io, slot, arena).ok()?;
        if io.read_pci(slot) != Some(initial) || io.read_mmio(prepared.bar(), 0)? != 0x10 {
            return None;
        }
        let (_, base, true) = io.mapping? else { return None; };
        let enabled = PciSnapshot { command: initial.command | 4, ..initial };
        Some(Self { slot, initial, enabled, io, base, prepared })
    }

    fn start(&mut self) -> bool {
        use ferric_usb_host::ohci;
        let selector = 0x8000_2804 | (u32::from(self.slot.function()) << 8);
        unsafe extern "C" { fn usbstand_set_command(selector: u32, command: u32); }
        self.io.read_pci(self.slot) == Some(self.initial) && unsafe {
            ohci::shared_prime(self.base, self.prepared.geometry(), || {
                if self.io.read_pci(self.slot) != Some(self.initial) { return false; }
                usbstand_set_command(selector, u32::from(self.enabled.command));
                self.io.read_pci(self.slot) == Some(self.enabled)
            })
        }
    }

    fn witness(&self) -> Witness {
        Witness { slot: self.slot, enabled: self.enabled, base: self.base,
            geometry: self.prepared.geometry() }
    }

    fn ready(&mut self) -> bool {
        self.io.read_pci(self.slot) == Some(self.enabled)
            && unsafe { ferric_usb_host::ohci::shared_ready(self.base, self.prepared.geometry(), false) }
    }
}

#[cfg(all(feature = "emulated-ehci-run", not(feature = "emulated-ehci-shared")))]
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

#[cfg(feature = "emulated-ehci-shared")]
fn run(arena_linear: u32, mount: bool) -> u32 {
    use ferric_usb_host::{ehci, ohci_admission::ARENA_BYTES};

    unsafe extern "C" {
        fn usbstand_set_command(selector: u32, command: u32);
    }

    if usbstand_can_unload() == 0 { return RETAINED; }
    if unsafe { usbstand_fw_cfg() } != u32::from_le_bytes(*b"QEMU") { return 5; }
    if unsafe { usbstand_fres_ready() } != FRES_READY { return 4; }
    let slot = Slot::bus0(5, 7).unwrap();
    let mut io = EhciIo { common: JemmPrepare { retained: false }, mapping: None };
    let Some(initial) = io.read_pci(slot) else { return 2; };
    if !mount || initial.id != 0x293a_8086 || initial.class_rev != 0x0c03_2003
        || initial.command & 6 != 2
        || arena_linear.checked_add(3 * ARENA_BYTES).is_none_or(|end| end > 0xa0000)
    { return 2; }
    let [first, second] = [Slot::bus0(5, 0).unwrap(), Slot::bus0(5, 1).unwrap()];
    let [Some(first_pci), Some(second_pci)] = [io.read_pci(first), io.read_pci(second)] else { return 2; };
    if [first_pci, second_pci].into_iter().any(|d| {
        d.id != 0x003f_106b || d.class_rev != 0x0c03_1000 || d.command & 6 != 2
            || d.bar0 == 0 || d.bar0 & 4095 != 0 || d.bar0 == initial.bar0
    }) || first_pci.bar0 == second_pci.bar0 { return 2; }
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
    let Some(mut c0) = Companion::admit(first, first_pci, arena_linear + ARENA_BYTES) else { return RETAINED; };
    let Some(mut c1) = Companion::admit(second, second_pci, arena_linear + 2 * ARENA_BYTES) else { return RETAINED; };
    {
        let ehci_page = prepared.geometry().physical();
        // The typed EHCI geometry publishes two full 4 KiB pages. Check
        // those against the entire 16 KiB physical region of each OHCI.
        let g0 = c0.prepared.geometry().arena_physical;
        let g1 = c1.prepared.geometry().arena_physical;
        let overlaps = |a: u32, al: u32, b: u32, bl: u32| {
            u64::from(a) < u64::from(b) + u64::from(bl)
                && u64::from(b) < u64::from(a) + u64::from(al)
        };
        if overlaps(ehci_page, 8192, g0, ARENA_BYTES)
            || overlaps(ehci_page, 8192, g1, ARENA_BYTES)
            || overlaps(g0, ARENA_BYTES, g1, ARENA_BYTES)
            || !c0.start() || !c1.start()
        { return RETAINED; }
    }
    let enable = || unsafe {
        if io.read_pci(slot) != Some(initial) { return false; }
        attempted = true;
        usbstand_set_command(selector, u32::from(enabled.command));
        io.read_pci(slot) == Some(enabled)
    };
    let started = unsafe {
        ehci::emulated_shared_start(&prepared, linear, enable, || [c0.ready(), c1.ready()])
            && c0.ready() && c1.ready()
            && ferric_usb_host::ohci::shared_arrived(c0.base)
            && ferric_usb_host::ohci::shared_arrived(c1.base)
            && ferric_usb_host::ohci::shared_bind_mouse(c0.base, c0.prepared.geometry())
    };
    if started && io.read_pci(slot) == Some(enabled)
        && unsafe { ferric_usb_host::ohci::gate1_usb_msc_bpb(0) } & 1 != 0
    {
        unsafe { *BLOCK.0.get() = Some(Block {
            slot, enabled, arena_linear,
                    companions: [c0.witness(), c1.witness()],
        }); }
        return 0;
    }
    if !attempted { return RETAINED; }
    let Some(current) = io.read_pci(slot) else { return RETAINED; };
    if current.id != enabled.id || current.bar0 != enabled.bar0
        || current.class_rev != enabled.class_rev || current.command == u16::MAX
    {
        return RETAINED;
    }
    if current.command == enabled.command {
        let _ = unsafe { ehci::emulated_halt() };
    }
    unsafe { usbstand_set_command(selector, u32::from(initial.command)) };
    RETAINED
}

#[cfg(feature = "emulated-ehci-shared")]
#[derive(Clone, Copy)]
struct Witness {
    slot: Slot,
    enabled: PciSnapshot,
    base: u32,
    geometry: ferric_usb_host::ohci_admission::Geometry,
}
#[cfg(feature = "emulated-ehci-shared")]
impl Witness {
    fn still_active(self, mouse_live: bool) -> bool {
        (JemmPrepare { retained: true }).read_pci(self.slot) == Some(self.enabled)
            && unsafe { ferric_usb_host::ohci::shared_ready(self.base, self.geometry, mouse_live) }
    }
}

#[cfg(feature = "emulated-ehci-fat")]
#[derive(Clone, Copy)]
struct Block {
    slot: Slot,
    enabled: PciSnapshot,
    arena_linear: u32,
    #[cfg(feature = "emulated-ehci-shared")]
    companions: [Witness; 2],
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
    #[cfg(feature = "emulated-ehci-shared")]
    {
        if !state.companions[0].still_active(true) || !state.companions[1].still_active(false) {
            unsafe { *BLOCK.0.get() = None; }
            return 0;
        }
        if verb == 0x1b { return u32::from_le_bytes(*b"M33S"); }
        if matches!(verb, 0x1c | 0x1d) {
            unsafe {
                ohci::gate1_usb_poll();
                if verb == 0x1c { return *SAMPLE.0.get(); }
                return core::mem::replace(&mut *EVENT.0.get(), 0);
            }
        }
    }
    let len = match verb {
        0x15 => 33,
        0x16 => 512,
        0x1a => return unsafe { ohci::gate1_usb_msc_media_check() },
        _ => return 0,
    };
    let Some(end) = ptr.checked_add(len) else { return 0; };
    #[cfg(not(feature = "emulated-ehci-shared"))]
    if ptr < 0x500 || end > 0xa0000
        || (ptr < state.arena_linear + ARENA_BYTES && end > state.arena_linear)
    { return 0; }
    #[cfg(feature = "emulated-ehci-shared")]
    if ptr < 0x500 || end > 0xa0000
        || (ptr < state.arena_linear + 3 * ARENA_BYTES && end > state.arena_linear)
    { return 0; }
    match verb {
        0x15 => unsafe { ohci::gate1_usb_msc_bpb(ptr) },
        0x16 => unsafe { ohci::gate1_usb_msc_read_sec(lba, ptr) },
        _ => 0,
    }
}

#[cfg(feature = "emulated-ehci-shared")]
struct Mouse(core::cell::UnsafeCell<u32>);
#[cfg(feature = "emulated-ehci-shared")]
unsafe impl Sync for Mouse {}
#[cfg(feature = "emulated-ehci-shared")]
static SAMPLE: Mouse = Mouse(core::cell::UnsafeCell::new(0));
#[cfg(feature = "emulated-ehci-shared")]
static EVENT: Mouse = Mouse(core::cell::UnsafeCell::new(0));

#[cfg(feature = "emulated-ehci-shared")]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_mouse_present() {}
#[cfg(feature = "emulated-ehci-shared")]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_mouse_feed(dx: i32, dy: i32, buttons: u8) {
    let x = dx.clamp(-128, 127) as i8 as u8;
    let y = dy.clamp(-128, 127) as i8 as u8;
    let sample = 0x0100_0000 | (u32::from(buttons) << 16)
        | (u32::from(y) << 8) | u32::from(x);
    unsafe {
        let prev = *EVENT.0.get();
        let dx_sum = i32::from(prev as u8 as i8) + i32::from(x as i8);
        let dy_sum = i32::from((prev >> 8) as u8 as i8) + i32::from(y as i8);
        *EVENT.0.get() = (sample & 0xffff_0000)
            | (u32::from(dy_sum.clamp(-128, 127) as i8 as u8) << 8)
            | u32::from(dx_sum.clamp(-128, 127) as i8 as u8);
        // Low-level SHRMSE can peek without stealing the DOS consumer's
        // signed movement or losing an actual button-up event.
        if x != 0 || y != 0 || buttons != 0 { *SAMPLE.0.get() = sample; }
    }
}
