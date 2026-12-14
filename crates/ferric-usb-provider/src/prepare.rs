// SPDX-License-Identifier: GPL-2.0-only
//! Prepare and release the standalone OHCI resources without activating USB.

use core::cell::UnsafeCell;
use ferric_usb_host::ohci_admission::{self, PciSnapshot, PrepareError, PrepareIo, Slot};

#[cfg(feature = "emulated-ehci-prepare")]
#[path = "ehci_prepare.rs"]
mod ehci;

// Dedicated EHCI coexistence fixture. The ordinary USBHOST owner is unchanged.
#[cfg(feature = "emulated-ehci-coexist")]
const OWNER: u32 = 0xfd0e;
#[cfg(not(feature = "emulated-ehci-coexist"))]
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

fn snapshot(slot: Slot) -> Option<PciSnapshot> {
    let snapshot = PciSnapshot {
        id: pci(slot, 0), class_rev: pci(slot, 8), bar0: pci(slot, 0x10),
        command: pci(slot, 4) as u16,
    };
    (snapshot.id != u32::MAX).then_some(snapshot)
}

#[cfg(any(
    not(feature = "ss2000m-prepare"),
    all(feature = "emulated-ohci", not(feature = "ss2000m-start"))
))]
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
    #[cfg(feature = "ss2000m-takeover")]
    adopted: Option<u32>,
}

impl JemmPrepare {
    fn new(retained: bool) -> Self {
        Self { retained, #[cfg(feature = "ss2000m-takeover")] adopted: None }
    }
}

impl PrepareIo for JemmPrepare {
    type Claim = u32;
    type Pin = (u32, u32);

    fn claim_controller(&mut self, slot: Slot) -> Option<Self::Claim> {
        let bdf = (u32::from(slot.device()) << 3) | u32::from(slot.function());
        #[cfg(feature = "ss2000m-takeover")]
        if let Some(claim) = self.adopted.take() {
            return (claim == bdf).then_some(claim);
        }
        (unsafe { usbstand_fres_claim(OWNER, PCI_RESOURCE, bdf, 0) } == 0).then_some(bdf)
    }

    fn read_pci(&mut self, slot: Slot) -> Option<PciSnapshot> {
        snapshot(slot)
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
    #[cfg(feature = "ss2000m-prepare")]
    let selected = ferric_usb_host::inventory::ss2000m_primary_ohci(super::pci_bus0);
    #[cfg(not(feature = "ss2000m-prepare"))]
    let selected = unique_ohci();
    let Some(slot) = selected else { return 3; };
    if unsafe { usbstand_fres_register(OWNER) } != 0 { return 4; }
    let mut io = JemmPrepare::new(false);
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

// Active adapters are separate opt-in builds. The two normal USBHOST
// builds and the SS 2000M prepare-only build have no activation entry.
#[cfg(feature = "ss2000m-release")]
#[path = "nec_release.rs"]
mod nec_release;

#[cfg(any(feature = "ss2000m-start", feature = "ss2000m-observe", feature = "ss2000m-release"))]
fn ss2000m_aperture_clear(primary: u32) -> bool {
    ferric_usb_host::inventory::ss2000m_start_aperture(
        primary, super::pci_bus0(0x0c, 1, 0x10), super::pci_bus0(0x0c, 2, 0x10),
    )
}

#[cfg(feature = "emulated-ohci")]
fn start_policy_still_clear(slot: Slot, initial: PciSnapshot) -> bool {
    #[cfg(feature = "ss2000m-takeover")]
    if !nec_release::still_bound(slot, initial) { return false; }
    if snapshot(slot) != Some(initial) { return false; }
    #[cfg(feature = "ss2000m-start")]
    if !ss2000m_aperture_clear(initial.bar0) { return false; }
    true
}

#[cfg(feature = "emulated-ohci")]
fn start_exit(status: u32, detail: u8) -> u32 {
    status | if cfg!(feature = "ss2000m-start") { u32::from(detail) << 16 } else { 0 }
}

#[cfg(feature = "emulated-ohci")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_emulated_once(arena_linear: u32, client_mode: u32) -> u32 {
    use ferric_usb_host::ohci;
    unsafe extern "C" {
        #[cfg(not(feature = "ss2000m-start"))]
        fn usbstand_fw_cfg() -> u32;
        #[cfg(not(feature = "ss2000m-takeover"))]
        fn usbstand_map(phys: u32) -> u32;
        fn usbstand_set_command(cfg: u32, command: u32);
    }
    #[cfg(all(feature = "ss2000m-start", not(feature = "ss2000m-mixed")))]
    if client_mode != 0 { return start_exit(5, 0x05); }
    #[cfg(all(feature = "ss2000m-mixed", not(feature = "ss2000m-block")))]
    if client_mode != 4 { return start_exit(5, 0x05); }
    #[cfg(feature = "ss2000m-block")]
    if client_mode != 5 && !(cfg!(feature = "ss2000m-exfat-write") && client_mode == 3) {
        return start_exit(5, 0x05);
    }
    #[cfg(not(feature = "ss2000m-start"))]
    if client_mode > 4 + u32::from(cfg!(feature = "block-readonly")) { return 5; }
    if usbstand_can_unload() == 0 { return start_exit(7, 0x07); }
    #[cfg(not(feature = "ss2000m-start"))]
    if unsafe { usbstand_fw_cfg() } != u32::from_le_bytes(*b"QEMU") { return 5; }
    if unsafe { usbstand_fres_ready() } != FRES_READY { return start_exit(4, 0x04); }
    #[cfg(feature = "ss2000m-start")]
    let selected = ferric_usb_host::inventory::ss2000m_primary_ohci(super::pci_bus0);
    #[cfg(not(feature = "ss2000m-start"))]
    let selected = unique_ohci();
    let Some(slot) = selected else { return start_exit(3, 0x03); };
    let mut io = JemmPrepare::new(false);
    let Some(initial) = io.read_pci(slot) else { return start_exit(2, 0x02); };
    // Require memory decode on and bus mastering off. Never rewrite a BAR.
    #[cfg(not(feature = "ss2000m-start"))]
    if initial.id != 0x003f_106b { return 2; }
    #[cfg(feature = "ss2000m-start")]
    if initial.id != 0x0035_1033 || !ss2000m_aperture_clear(initial.bar0)
    { return start_exit(2, 0x09); }
    #[cfg(feature = "ss2000m-takeover")]
    let (initial, takeover_base) = {
        if initial.command != 6 { return start_exit(2, 0x0b); }
        // Validate the caller arena before requesting even the firmware handoff.
        let bytes = ferric_usb_host::ohci_admission::ARENA_BYTES;
        if arena_linear < 0x500 || arena_linear & 15 != 0
            || arena_linear.checked_add(bytes).is_none_or(|end| end > 0xa0000)
        { return start_exit(5, 0x05); }
        match nec_release::reach_off(slot, initial, client_mode == 3) {
            Ok(pair) => {
                io.adopted = Some((u32::from(slot.device()) << 3) | u32::from(slot.function()));
                io.retained = true;
                pair
            }
            Err(verdict) => return verdict,
        }
    };
    #[cfg(not(feature = "ss2000m-takeover"))]
    {
        if initial.command & 6 != 2 { return start_exit(2, 0x0b); }
        if unsafe { usbstand_fres_register(OWNER) } != 0 { return start_exit(4, 0x0c); }
    }
    let prepared = match ohci_admission::prepare(&mut io, slot, arena_linear) {
        Ok(p) => p,
        Err(_) => {
            if !io.retained {
                io.retained |= unsafe { usbstand_fres_unregister(OWNER) } != 0;
            }
            if io.retained {
                unsafe { *RETAIN.0.get() = true; }
                return start_exit(7, 0x0d);
            }
            return start_exit(4, 0x0e);
        }
    };
    let cfg = 0x8000_0004 | (u32::from(slot.device()) << 11)
        | (u32::from(slot.function()) << 8);
    // From here on, keep the claim, mapped page and DOS arena for the
    // rest of this guest boot. Controller stop is not permission to free.
    unsafe { *RETAIN.0.get() = true; }
    if io.read_pci(slot) != Some(initial) { return start_exit(7, 0x11); }
    #[cfg(feature = "ss2000m-takeover")]
    let base = {
        if prepared.bar() != initial.bar0 { return start_exit(7, 0x11); }
        takeover_base
    };
    #[cfg(not(feature = "ss2000m-takeover"))]
    let base = unsafe { usbstand_map(prepared.bar()) };
    if base == 0 { return start_exit(7, 0x0a); }
    let mut master_attempted = false;
    let enabled = PciSnapshot { command: initial.command | 4, ..initial };
    let initial_still_clear = || {
        #[cfg(feature = "ss2000m-takeover")]
        if !nec_release::still_released(slot, initial, base) { return false; }
        start_policy_still_clear(slot, initial)
    };
    let result = unsafe {
        ohci::start_prepared_ohci(base, &prepared, client_mode,
            initial_still_clear,
            || {
                if !initial_still_clear() { return false; }
                master_attempted = true;
                usbstand_set_command(cfg, u32::from(enabled.command));
                #[cfg(feature = "ss2000m-takeover")]
                if !nec_release::still_released(slot, enabled, base) { return false; }
                snapshot(slot) == Some(enabled)
            })
    };
    // Best-effort stop after a possible master enable. Only write PCI when
    // the exact function still reports the expected identity and BAR.
    if !master_attempted {
        return start_exit(7, result.err().map_or(0x14, ohci::StartError::detail));
    }
    let result = match result {
        Ok((count, classes)) if matches!(client_mode, 2 | 3 | 4 | 5) => {
            #[cfg(feature = "ss2000m-takeover")]
            let owner_clear = nec_release::still_released(slot, enabled, base);
            #[cfg(not(feature = "ss2000m-takeover"))]
            let owner_clear = true;
            if owner_clear && io.read_pci(slot) == Some(enabled) && live_aperture_clear(enabled) {
                unsafe { *EMU_BLOCK.0.get() = Some(EmuBlock { slot, enabled, arena_linear, mode: client_mode,
                    #[cfg(feature = "ss2000m-takeover")] base }); }
                return (u32::from(classes) << 16) | (u32::from(count) << 8);
            }
            // A successful stop can never turn failed service admission into
            // DOS success: the resident clients would install inactive hooks.
            Err(ohci::StartError::PciDrift)
        }
        result => result,
    };
    let Some(current) = io.read_pci(slot) else { return start_exit(7, 0x17); };
    if current.id != initial.id || current.bar0 != initial.bar0
        || current.class_rev != initial.class_rev || current.command == u16::MAX
    { return start_exit(7, 0x17); }
    // A sibling may now alias the mapped BAR, or memory decoding may
    // have gone away. Do not touch MMIO in either case. Best-effort clear
    // bus mastering on the exact function just reidentified, then retain
    // all resources without claiming stop or restoration.
    #[cfg(feature = "ss2000m-takeover")]
    if current != enabled || !nec_release::still_released(slot, current, base) {
        return start_exit(7, 0x17);
    }
    if current.command & 2 == 0 || !live_aperture_clear(current) {
        if current.command & 4 != 0 {
            unsafe { usbstand_set_command(cfg, u32::from(current.command & !4)); }
        }
        return start_exit(7, 0x17);
    }
    let stopped = unsafe { ohci::emulated_stop(base) };
    #[cfg(feature = "ss2000m-takeover")]
    if !nec_release::still_released(slot, current, base) { return start_exit(7, 0x17); }
    unsafe { usbstand_set_command(cfg, u32::from(initial.command)); }
    if !stopped { return start_exit(7, 0x18); }
    if io.read_pci(slot) != Some(initial) { return start_exit(7, 0x19); }
    match result {
        Ok((count, classes)) => (u32::from(classes) << 16) | (u32::from(count) << 8),
        Err(reason) => start_exit(7, reason.detail()),
    }
}

#[cfg(any(feature = "emulated-ohci", feature = "emulated-ehci-run"))]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_port_read8(port: u16) -> u8 {
    let val: u8;
    unsafe { core::arch::asm!("in al,dx", in("dx") port, out("al") val, options(nomem, nostack)); }
    val
}
#[cfg(any(feature = "emulated-ohci", feature = "emulated-ehci-run"))]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_port_write8(port: u16, val: u8) {
    unsafe { core::arch::asm!("out dx,al", in("dx") port, in("al") val, options(nomem, nostack)); }
}
#[cfg(any(feature = "emulated-ohci", feature = "emulated-ehci-run"))]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_delay_ms(ms: u32) {
    unsafe fn pit0_read() -> u16 {
        {
            usb_host_port_write8(0x43, 0x00); // latch Channel 0 count without altering mode/reload
            let lo = usb_host_port_read8(0x40) as u16;
            let hi = usb_host_port_read8(0x40) as u16;
            lo | (hi << 8)
        }
    }
    // PIT runs at 1,193,182 Hz (Mode 3 square-wave decrements by 2 per tick ->
    // ~2,386 counts/ms; Mode 2 rate-generator -> ~1,193 counts/ms).
    let target = ms.saturating_mul(2386);
    let max_iters = ms.saturating_mul(200_000).max(200_000);
    let mut prev = unsafe { pit0_read() };
    let mut elapsed: u32 = 0;
    let mut iters: u32 = 0;
    while elapsed < target && iters < max_iters {
        let cur = unsafe { pit0_read() };
        elapsed = elapsed.saturating_add(prev.wrapping_sub(cur) as u32);
        prev = cur;
        iters += 1;
    }
}

#[cfg(feature = "emulated-ohci")]
#[derive(Clone, Copy)]
struct EmuBlock {
    slot: Slot,
    enabled: PciSnapshot,
    arena_linear: u32,
    mode: u32,
    #[cfg(feature = "ss2000m-takeover")]
    base: u32,
}
#[cfg(feature = "emulated-ohci")]
struct BlockState(UnsafeCell<Option<EmuBlock>>);
#[cfg(feature = "emulated-ohci")]
unsafe impl Sync for BlockState {}
#[cfg(feature = "emulated-ohci")]
static EMU_BLOCK: BlockState = BlockState(UnsafeCell::new(None));

#[cfg(feature = "emulated-ohci")]
fn live_aperture_clear(state: PciSnapshot) -> bool {
    #[cfg(feature = "ss2000m-mixed")]
    return ss2000m_aperture_clear(state.bar0);
    #[cfg(not(feature = "ss2000m-mixed"))]
    { let _ = state; true }
}

// Fixed read-only V86 service surface for the polled FAT and mouse adapters.
// Never links a WRITE, cache flush, or eject entry.
#[cfg(feature = "emulated-ohci")]
fn live_emu_block() -> Option<EmuBlock> {
    if cfg!(all(feature = "ss2000m-start", not(feature = "ss2000m-mixed"))) { return None; }
    let state = (unsafe { *EMU_BLOCK.0.get() })?;
    #[cfg(feature = "ss2000m-takeover")]
    if !nec_release::still_released(state.slot, state.enabled, state.base) {
        unsafe { *EMU_BLOCK.0.get() = None; }
        return None;
    }
    if JemmPrepare::new(true).read_pci(state.slot) != Some(state.enabled)
        || !live_aperture_clear(state.enabled)
    {
        unsafe { *EMU_BLOCK.0.get() = None; }
        return None;
    }
    Some(state)
}

// Trusted ring-0 filesystem modules provide their own output buffers. The
// assembly bridge serializes access and uses the controller's private stack.
#[cfg(feature = "block-readonly")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_blk_version() -> u32 {
    if raw_block_live() { abi::fs_abi::FERRIC_BLK_ABI_VERSION } else { 0 }
}

#[cfg(feature = "block-readonly")]
fn raw_block_live() -> bool {
    unsafe extern "C" { fn usbstand_core_absent() -> u32; }
    (unsafe { usbstand_core_absent() == 1 }) && live_emu_block().is_some_and(|state| state.mode == 5)
}

#[cfg(feature = "block-readonly")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn usbstand_blk_info(out_lin: u32) -> u32 {
    if !raw_block_live() { return 0; }
    unsafe { ferric_usb_host::ohci::gate1_blk_info(out_lin) }
}

#[cfg(feature = "block-readonly")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn usbstand_blk_read(lba: u32, out_lin: u32) -> u32 {
    if !raw_block_live() { return 0; }
    #[cfg(feature = "scoped-fat-write")]
    {
        let Some(generation) = fat_live_generation() else { stop_scoped_writes(); return 0; };
        let ok = unsafe { ferric_usb_host::ohci::gate1_usb_msc_read_sec(lba, out_lin) } == 1;
        if !ok || fat_live_generation() != Some(generation) {
            stop_scoped_writes();
            return 0;
        }
        1
    }
    #[cfg(not(feature = "scoped-fat-write"))]
    unsafe { ferric_usb_host::ohci::gate1_usb_msc_read_sec(lba, out_lin) }
}

#[cfg(feature = "emulated-ohci")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_emulated_block(verb: u32, lba: u32, ptr: u32) -> u32 {
    use ferric_usb_host::ohci;
    let Some(state) = live_emu_block() else { return 0; };
    // The HID-only session may poll and report, never expose storage.
    if state.mode == 3 && !matches!(verb, 0x1c..=0x1f) { return 0; }
    #[cfg(feature = "scoped-fat-write")]
    if (0x6b..=0x70).contains(&verb) {
        return if state.mode == 5 { native_fat_write::dispatch(state, verb, lba, ptr) } else { 0 };
    }
    #[cfg(all(feature = "fat-write-fixture", not(feature = "ss2000m-start")))]
    if verb == 0x71 {
        return if state.mode == 5 { exfat_write_fixture::create(lba, ptr) } else { 0 };
    }
    #[cfg(all(feature = "fat-write-fixture", not(feature = "ss2000m-start")))]
    if (0x6b..=0x70).contains(&verb) {
        return if state.mode == 5 { fat_write_fixture::dispatch(state, verb, lba, ptr) } else { 0 };
    }
    #[cfg(feature = "fat-units")]
    if (0x60..=0x6a).contains(&verb) {
        return if state.mode == 5 { fat_unit_dispatch(state, verb, lba, ptr) } else { 0 };
    }
    #[cfg(feature = "scoped-exfat-write")]
    if verb == 0x1e && matches!(state.mode, 3 | 5) {
        // One real OHCI poll, then consume the queued reports individually.
        if lba == 1 { unsafe { ohci::gate1_usb_poll(); } }
        else if lba != 0 { return 0; }
        return unsafe { (&mut *DOS_REPORTS.0.get()).take() };
    }
    #[cfg(feature = "scoped-exfat-write")]
    if verb == 0x1f && matches!(state.mode, 3 | 5) {
        if lba != 0 || !fat_buffer(state, ptr, 48) { return 0; }
        let (buf, total) = ohci::mouse_diag_snapshot(unsafe { *DOS_FEED_BTN_OR.0.get() as u8 });
        unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), ptr as *mut u8, buf.len()); }
        return (48u32 << 16) | (total & 0xffff);
    }
    if matches!(verb, 0x1c | 0x1d) && matches!(state.mode, 3 | 4 | 5) {
        unsafe { ohci::gate1_usb_poll(); }
        if verb == 0x1c {
            return unsafe { *EMU_MOUSE.0.get() };
        }
        let e = unsafe { &mut *EMU_EVENT.0.get() };
        let value = *e;
        *e = 0;
        return value;
    }
    if !matches!(state.mode, 2 | 4) { return 0; }
    let len = match verb {
        0x15 => 33,
        0x16 => 512,
        0x1a => return unsafe { ohci::gate1_usb_msc_media_check() },
        _ => return 0,
    };
    let Some(end) = ptr.checked_add(len) else { return 0; };
    if ptr < 0x500 || end > 0xa0000
        || (ptr < state.arena_linear + ohci_admission::ARENA_BYTES && end > state.arena_linear)
    { return 0; }
    match verb {
        0x15 => unsafe { ohci::gate1_usb_msc_bpb(ptr) },
        0x16 => unsafe { ohci::gate1_usb_msc_read_sec(lba, ptr) },
        _ => 0,
    }
}

#[cfg(feature = "fat-units")]
struct FatState {
    map: Option<ferric_usb_host::fat_units::FatUnits>,
    assigned: u8,
    pending: Option<u16>,
}
#[cfg(feature = "fat-units")]
struct FatBinding(UnsafeCell<FatState>);
#[cfg(feature = "fat-units")]
unsafe impl Sync for FatBinding {}
#[cfg(feature = "fat-units")]
static FAT_UNITS: FatBinding =
    FatBinding(UnsafeCell::new(FatState { map: None, assigned: 0, pending: None }));

#[cfg(feature = "fat-units")]
fn fat_info() -> Option<abi::fs_abi::BlkDevInfo> {
    use abi::fs_abi::{BlkDevInfo, BLK_FLAG_EJECTED, BLK_FLAG_MEDIA_CHANGED, BLK_FLAG_READY};
    let mut info = BlkDevInfo::empty();
    let ok = unsafe { ferric_usb_host::ohci::gate1_blk_info((&mut info as *mut BlkDevInfo) as u32) };
    (ok == 1 && info.sector_size == 512 && info.total_sectors != 0 && info.media_gen != 0
        && info.flags & (BLK_FLAG_READY | BLK_FLAG_EJECTED | BLK_FLAG_MEDIA_CHANGED)
            == BLK_FLAG_READY).then_some(info)
}

#[cfg(feature = "fat-units")]
fn fat_live_generation() -> Option<u16> {
    let probe = unsafe { ferric_usb_host::ohci::gate1_usb_msc_media_check() };
    if probe as u16 != 1 { return None; }
    fat_info().filter(|info| info.media_gen == (probe >> 16) as u16).map(|info| info.media_gen)
}

#[cfg(feature = "fat-units")]
fn fat_unit_dispatch(state: EmuBlock, verb: u32, arg: u32, dst: u32) -> u32 {
    use ferric_usb_host::{fat_units::FatUnits, ohci};
    // Serialized by the Jemm V86 dispatch. Never replaced after publication.
    let binding = unsafe { &mut *FAT_UNITS.0.get() };
    if verb == 0x68 {
        return u8::try_from(arg).ok().map_or(0, classify_mount_slot);
    }
    if verb == 0x69 || verb == 0x6a {
        let Ok(key) = u16::try_from(arg) else { return 0; };
        if verb == 0x6a {
            if binding.pending == Some(key) { binding.pending = None; return 1; }
            return 0;
        }
        if !(2..26).contains(&(key as u8)) || binding.pending.is_some()
            || classify_mount_slot((key >> 8) as u8) != 1 { return 0; }
        binding.pending = Some(key);
        return 1;
    }
    if verb == 0x60 {
        // DEVLOAD provides the DOS-assigned first drive. Refuse if it
        // silently moved a selected mount to a different letter.
        let selected = match binding.pending.take() {
            Some(k) if arg == u32::from(k as u8) => Some((k >> 8) as u8),
            Some(_) => return 0,
            None if binding.assigned == 0 => None,
            None => return 0,
        };
        if binding.map.is_none() {
            let Some(info) = fat_info() else { return 0; };
            let Ok(units) = FatUnits::discover(info.total_sectors,
                || fat_live_generation().filter(|&g| g == info.media_gen),
                |lba, out| unsafe { ohci::gate1_usb_msc_read_sec(lba, out.as_mut_ptr() as u32) == 1 },
            ) else { return 0; };
            binding.map = Some(units);
        }
        let Some(units) = binding.map.as_mut() else { return 0; };
        let generation = fat_live_generation();
        if let Some(selected) = selected {
            let Some(i) = units.index_for_slot(selected) else { return 0; };
            if binding.assigned & (1 << i) != 0 || units.unit(i, generation).is_none() {
                return 0;
            }
            binding.assigned |= 1 << i;
            return (u32::from(i) << 8) | 1;
        }
        if units.unit(0, generation).is_none() { return 0; }
        let count = units.count();
        binding.assigned = (1 << count) - 1;
        return u32::from(count);
    }
    let Some(units) = binding.map.as_mut() else { return 0; };
    if verb == 0x61 || verb == 0x62 {
        let Some(index) = u8::try_from(arg).ok() else { return 0; };
        if index >= 4 || binding.assigned & (1 << index) == 0 { return 0; }
        let Some(unit) = units.unit(index, fat_live_generation()) else { return 0; };
        if verb == 0x61 { return 1; }
        if !fat_buffer(state, dst, 53) { return 0; }
        let bpb = unit.dos_bpb();
        unsafe {
            core::ptr::write_bytes(dst as *mut u8, 0, 53);
            core::ptr::copy_nonoverlapping(bpb.as_ptr(), dst as *mut u8, bpb.len());
        }
        return 1;
    }
    if !(0x64..=0x67).contains(&verb) || !fat_buffer(state, dst, 512) { return 0; }
    // Reads stay relative to the validated, fixed unit; no DOS raw-LBA verb.
    // Check current transport state before any transfer.
    let index = (verb - 0x64) as u8;
    if binding.assigned & (1 << index) == 0 { return 0; }
    #[cfg(feature = "scoped-fat-write")]
    let seen = fat_live_generation();
    #[cfg(not(feature = "scoped-fat-write"))]
    let seen = fat_info().map(|i| i.media_gen);
    let Some(unit) = units.unit(index, seen) else { return 0; };
    let Some(lba) = unit.translate(arg, 1) else { return 0; };
    // Read into private scratch, then recheck media before exposing bytes.
    let mut out = [0; 512];
    if unsafe { ohci::gate1_usb_msc_read_sec(lba, out.as_mut_ptr() as u32) } != 1 {
        let _ = units.unit(0, None);
        #[cfg(feature = "scoped-fat-write")]
        stop_scoped_writes();
        return 0;
    }
    #[cfg(feature = "scoped-fat-write")]
    let checked = fat_live_generation();
    #[cfg(not(feature = "scoped-fat-write"))]
    let checked = fat_info().map(|i| i.media_gen);
    if units.unit(index, checked).is_none() {
        #[cfg(feature = "scoped-fat-write")]
        stop_scoped_writes();
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(out.as_ptr(), dst as *mut u8, 512); }
    1
}

#[cfg(feature = "fat-units")]
fn classify_mount_slot(slot: u8) -> u32 {
    use abi::partition::{self, Kind};
    use ferric_usb_host::{fat_slots, ohci};
    if !(1..=128).contains(&slot) { return 0; }
    let Some(info) = fat_info() else { return 0; };
    if fat_live_generation() != Some(info.media_gen) { return 0; }
    let mut kind = 0;
    let result = partition::visit(info.total_sectors,
        |lba, out| unsafe { ohci::gate1_usb_msc_read_sec(lba, out.as_mut_ptr() as u32) == 1 },
        |p, read| {
            if p.slot != slot { return false; }
            let mut b = [0u8; 512];
            if read(p.first, &mut b) {
                let large_fs = matches!(p.kind, Kind::GptBasic | Kind::Mbr(7));
                kind = match &b[3..11] {
                    b"EXFAT   " if large_fs => 2,
                    b"NTFS    " if large_fs => 3,
                    _ if !matches!(p.kind, Kind::Mbr(7)) && fat_slots::has_geometry(p, &b) => 1,
                    _ => 0,
                };
            }
            true
        });
    if result.is_ok() && fat_live_generation() == Some(info.media_gen) { kind } else { 0 }
}

#[cfg(all(feature = "fat-write-fixture", not(feature = "ss2000m-start")))]
#[path = "fat_write_fixture.rs"]
mod fat_write_fixture;

#[cfg(feature = "fat-units")]
fn fat_buffer(state: EmuBlock, dst: u32, len: u32) -> bool {
    dst >= 0x500 && dst.checked_add(len).is_some_and(|end| {
        end <= 0xa0000 &&
            !(dst < state.arena_linear + ohci_admission::ARENA_BYTES && end > state.arena_linear)
    })
}

#[cfg(feature = "emulated-ohci")]
struct MouseSample(UnsafeCell<u32>);
#[cfg(feature = "emulated-ohci")]
unsafe impl Sync for MouseSample {}
#[cfg(feature = "emulated-ohci")]
static EMU_MOUSE: MouseSample = MouseSample(UnsafeCell::new(0));
#[cfg(feature = "emulated-ohci")]
static EMU_EVENT: MouseSample = MouseSample(UnsafeCell::new(0));
#[cfg(feature = "scoped-exfat-write")]
struct DosReports(UnsafeCell<ferric_usb_host::dos_mouse::Reports>);
#[cfg(feature = "scoped-exfat-write")]
unsafe impl Sync for DosReports {}
#[cfg(feature = "scoped-exfat-write")]
static DOS_REPORTS: DosReports = DosReports(UnsafeCell::new(ferric_usb_host::dos_mouse::Reports::new()));
#[cfg(feature = "scoped-exfat-write")]
static DOS_FEED_BTN_OR: MouseSample = MouseSample(UnsafeCell::new(0));

#[cfg(feature = "emulated-ohci")]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_mouse_present() {}
#[cfg(feature = "emulated-ohci")]
#[unsafe(no_mangle)]
pub extern "C" fn usb_host_mouse_feed(dx: i32, dy: i32, buttons: u8) {
    let x = dx.clamp(-128,127) as i8 as u8;
    let y = dy.clamp(-128,127) as i8 as u8;
    let sample = 0x0100_0000 | (u32::from(buttons) << 16)
        | (u32::from(y) << 8) | u32::from(x);
    #[cfg(feature = "scoped-exfat-write")]
    unsafe {
        *DOS_FEED_BTN_OR.0.get() |= u32::from(buttons);
        (&mut *DOS_REPORTS.0.get()).feed(sample);
    }

    // Keep the last non-idle report through the DOS poll.
    let previous = unsafe { *EMU_EVENT.0.get() };
    let dx_sum = i32::from(previous as u8 as i8) + i32::from(x as i8);
    let dy_sum = i32::from((previous >> 8) as u8 as i8) + i32::from(y as i8);
    let event = (sample & 0xffff_0000)
        | (u32::from(dy_sum.clamp(-128,127) as i8 as u8) << 8)
        | u32::from(dx_sum.clamp(-128,127) as i8 as u8);
    unsafe { *EMU_EVENT.0.get() = event; }
    if x != 0 || y != 0 || buttons != 0 {
        unsafe { *EMU_MOUSE.0.get() = sample; }
    }
}

// Observation only. No broker claims, DMA arena, PCI command writes or
// controller writes. The result says nothing about exclusive ownership.
#[cfg(feature = "ss2000m-observe")]
#[unsafe(no_mangle)]
pub extern "C" fn usbstand_nec_observe() -> u32 {
    unsafe extern "C" {
        fn usbstand_ehci_reserve() -> u32;
        fn usbstand_ehci_commit(linear: u32, phys: u32) -> u32;
        fn usbstand_ehci_unmap(linear: u32) -> u32;
    }
    const UNKNOWN: u32 = 0xffff_0000;
    if usbstand_can_unload() == 0 { return UNKNOWN | 7; }
    let Some(slot) = ferric_usb_host::inventory::ss2000m_primary_ohci(super::pci_bus0)
        else { return UNKNOWN | 3; };
    let Some(before) = snapshot(slot) else { return UNKNOWN | 3; };
    let cmd = u32::from(before.command) << 16;
    let stable = || snapshot(slot) == Some(before) && ss2000m_aperture_clear(before.bar0);
    if before.id != 0x0035_1033 || before.class_rev != 0x0c03_1041
        || before.command == u16::MAX || before.command & 2 == 0 || !stable()
    {
        return cmd | 2;
    }
    let base = unsafe { usbstand_ehci_reserve() };
    if base == 0 || base == u32::MAX { return cmd | 4; }
    let status = if !stable() {
        5
    } else if base & 4095 != 0 || base.checked_add(4095).is_none()
        || unsafe { usbstand_ehci_commit(base, before.bar0) } == 0
    {
        4
    } else if !stable() {
        5
    } else {
        let mut read = |offset| unsafe {
            core::ptr::read_volatile((base as usize + offset as usize) as *const u32)
        };
        #[cfg(not(feature = "ss2000m-ownership-flags"))]
        let result = ferric_usb_host::ohci_idle::observe(&mut read).map(|_| 0);
        #[cfg(feature = "ss2000m-ownership-flags")]
        let result = ferric_usb_host::ohci_idle::ownership_flags(&mut read).map(|flags|
            0x30 | u32::from(flags.routed_to_firmware) | (u32::from(flags.emulation_enabled) << 1));
        if !stable() { 5 } else { result.unwrap_or_else(|reason| reason as u32) }
    };
    if unsafe { usbstand_ehci_unmap(base) } != 1 {
        unsafe { *RETAIN.0.get() = true; }
        return cmd | 7;
    }
    cmd | status
}

#[cfg(all(feature = "fat-write-fixture", not(feature = "ss2000m-start")))]
#[path = "exfat_write_fixture.rs"]
mod exfat_write_fixture;
#[cfg(any(feature = "scoped-exfat-write", all(feature = "fat-write-fixture", not(feature = "ss2000m-start"))))]
#[path = "exfat_transaction.rs"]
mod exfat_transaction;
#[cfg(any(feature = "scoped-exfat-write", all(feature = "fat-write-fixture", not(feature = "ss2000m-start"))))]
pub(crate) use exfat_transaction::exfat_ro;

// Dedicated ring-0 whole-file commit, absent on all read-only releases.
#[cfg(any(feature = "scoped-exfat-write", all(feature = "exfat-dos-fixture", not(feature = "ss2000m-start"))))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn usbstand_exfat_commit(src: u32, len_slot: u32, name: u32) -> u32 {
    let len = len_slot & 0xffff;
    let slot = len_slot >> 16;
    #[cfg(not(feature = "scoped-exfat-write"))]
    if slot != 0 { return 0; }
    #[cfg(feature = "scoped-exfat-write")]
    if !(1..=128).contains(&slot) { return 0; }
    if !raw_block_live() || !(1..=abi::dos_create_name::MAX_CREATE_BYTES as u32).contains(&len)
        || src < 0x10000 || src.checked_add(len).is_none()
        || name < 0x10000 || name.checked_add(12).is_none()
    { return 0; }
    // The linked caller holds a private, validated JLM-owned request buffer.
    let payload = unsafe { core::slice::from_raw_parts(src as *const u8, len as usize) };
    let raw = unsafe { &*(name as *const [u8; 12]) };
    let n = raw.iter().position(|&x| x == 0).unwrap_or(raw.len());
    if raw[n..].iter().any(|&x| x != 0) { return 0; }
    let Some(parsed) = abi::dos_create_name::parse(&raw[..n]) else { return 0; };
    let mut wide = [0u16; 12];
    for (dst, src) in wide.iter_mut().zip(parsed.ascii) { *dst = u16::from(src); }
    #[cfg(feature = "scoped-exfat-write")]
    return native_exfat_write::commit(slot as u8, &wide[..n], payload);
    #[cfg(not(feature = "scoped-exfat-write"))]
    exfat_write_fixture::create_with_payload(&wide[..n], payload, false)
}

#[cfg(feature = "scoped-fat-write")]
#[path = "native_fat_write.rs"]
mod native_fat_write;

#[cfg(feature = "scoped-exfat-write")]
#[path = "native_exfat_write.rs"]
mod native_exfat_write;


#[cfg(feature = "scoped-fat-write")]
static STOP_SCOPED_WRITES: Flag = Flag(UnsafeCell::new(false));
#[cfg(feature = "scoped-fat-write")]
fn scoped_writes_stopped() -> bool {
    unsafe { *STOP_SCOPED_WRITES.0.get() }
}
#[cfg(feature = "scoped-fat-write")]
fn stop_scoped_writes() {
    unsafe { *STOP_SCOPED_WRITES.0.get() = true; }
}
