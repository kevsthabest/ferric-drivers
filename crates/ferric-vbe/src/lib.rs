//! Standalone VBE + 2D Acceleration JLM (`VBE.JLM`, DDB device ID `0xFD04`).
//!
//! Repo-portable module depending ONLY on `crates/abi` (ZERO dependency on
//! `gate1-svc`). Compiled for `targets/i386-unknown-none.json`
//! (`-x87,-mmx,-sse,-sse2`, `panic = "abort"`):
//! - Strictly read-only with respect to storage (ZERO storage writes, ZERO INT 21h).
//! - Clean software LFB 2D path (`FillRect`, `BitBlt`, `GetCaps`, `SetLfb`, `Sync`).
//! - Trident CyberBlade XP-Ai1 (`1023:8820`) PCI BAR1 MMIO BladeXP 2D GE acceleration
//!   dispatched behind [`trident_2d::Accel2d`] with automatic fallback to `sw_2d`.

#![cfg_attr(not(test), no_std)]
#![deny(warnings)]

pub mod sw_2d;
pub mod trident_2d;
pub mod vram_arena;
pub mod trident_cursor;
pub mod core_regs;

use abi::vbe_abi::{
    FERRIC_VBE_ABI_VERSION, VBE_ACCEL_SW, VBE_ACCEL_TRIDENT_8820, VBE_CAP_BIT_BLT,
    VBE_CAP_DAC_FORMAT, VBE_CAP_DISPLAY_START, VBE_CAP_FILL_RECT, VBE_CAP_HW_TRIDENT_2D,
    VBE_CAP_HW_CURSOR, VBE_CAP_LFB_MAPPED, VBE_CAP_PALETTE, VBE_CAP_PM32_API, VBE_CAP_POWER,
    VBE_CAP_SCANLINE, VBE_CAP_SURFACES, VBE_CAP_SW_2D, VBE_CAP_RGB555_SW, VBE_CAP_UPLOAD,
    VBE_CAP_DRAW_LINE, VBE_CAP_PATTERN_FILL, VBE_CAP_ROP3, VBE_PF_TRANSPARENT_BG, VBE_ROP_SRCCOPY,
    VBE_CURSOR_IMAGE_BYTES, VBE_DS_SCHEDULED, VBE_DS_WAIT, VBE_ERR_BUSY, VBE_ERR_HW_TIMEOUT, VBE_ERR_INVALID_MODE,
    VBE_ERR_INVALID_PTR, VBE_ERR_INVALID_RECT, VBE_ERR_MAP_FAILED, VBE_ERR_NOT_CONFIGURED,
    VBE_ERR_UNSUPPORTED, VBE_OK, VBE_PAL_SECONDARY, VBE_PAL_WAIT_RETRACE, VBE_PM_OFF, VBE_PM_ON,
    VBE_PM_REDUCED_ON, VBE_PM_STANDBY, VBE_PM_SUSPEND, VBE_PM_VERSION, VBE_SL_BYTES, VbeBlitReq,
    VbeBlitSurfaceReq, VbeCaps, VbeConfigureArenaReq, VbeCreateSurfaceReq, VbeCursorAcquireReq,
    VbeCursorColorsReq, VbeCursorMoveReq, VbeCursorSetImageReq, VbeDestroySurfaceReq,
    VbeDrawLineReq, VbeFillReq, VbeGetCurrentModeReq, VbeGetDacFormatReq, VbeGetDisplayStartReq,
    VbeGetPaletteDataReq, VbeGetPowerStateReq, VbeGetScanlineReq, VbeModeDesc, VbePatternFillReq,
    VbeSetDacFormatReq, VbeSetDisplayStartReq, VbeSetPaletteDataReq, VbeSetPowerStateReq,
    VbeSetScanlineReq, VbeUploadReq, VbeUploadSurfaceReq, VbeWindowReq,
};
use core::cell::UnsafeCell;
use core_regs::{
    CoreRegs, LegacyCoreRegs, DAC_RESET_BITS, SCANLINE_GRANULARITY, SCANLINE_MAX_BYTES,
    START_MAX_UNITS, START_UNIT_BYTES,
};
use trident_2d::{
    Accel2d, LiveMmioBus, TRIDENT_MMIO_PAGES, Trident2dEngine, TridentPciInfo, VgaPio,
};
use trident_cursor::{CursorRegs, CursorSession, LegacyCursorRegs, CURSOR_ALIGNMENT, CURSOR_BYTES, CURSOR_LIMIT};
use vram_arena::{SurfaceHandle, VramArena};

// The ABI's fixed image size and the session's must never drift apart.
const _: () = assert!(CURSOR_BYTES as u32 == VBE_CURSOR_IMAGE_BYTES);

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

// Ring-0 JEMM VMM physical-to-linear mapping helper provided by asm/vbe_jlm.asm.
#[cfg(not(test))]
unsafe extern "C" {
    fn vbe_map_mmio(phys: u32, npages: u32) -> u32;
    fn vbe_unmap_mmio(linear: u32) -> u32;
}

#[cfg(test)]
unsafe fn vbe_map_mmio(_phys: u32, _npages: u32) -> u32 {
    0
}

/// Test-only count of unmap calls, so lifecycle tests can prove the
/// detach and re-init paths actually release their reservations
/// instead of just zeroing the fields that remember them.
#[cfg(test)]
static UNMAP_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[cfg(test)]
unsafe fn vbe_unmap_mmio(_linear: u32) -> u32 {
    UNMAP_CALLS.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
    1
}

#[cfg(target_arch = "x86")]
unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    unsafe {
        core::arch::asm!("in al, dx", in("dx") port, out("al") val, options(nomem, nostack));
    }
    val
}

#[cfg(target_arch = "x86")]
unsafe fn outb(port: u16, val: u8) {
    unsafe {
        core::arch::asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack));
    }
}

#[cfg(target_arch = "x86")]
unsafe fn inl(port: u16) -> u32 {
    let val: u32;
    unsafe {
        core::arch::asm!("in eax, dx", in("dx") port, out("eax") val, options(nomem, nostack));
    }
    val
}

#[cfg(target_arch = "x86")]
unsafe fn outl(port: u16, val: u32) {
    unsafe {
        core::arch::asm!("out dx, eax", in("dx") port, in("eax") val, options(nomem, nostack));
    }
}

#[cfg(not(target_arch = "x86"))]
unsafe fn inb(_port: u16) -> u8 {
    0
}

#[cfg(not(target_arch = "x86"))]
unsafe fn outb(_port: u16, _val: u8) {}

#[cfg(not(target_arch = "x86"))]
unsafe fn inl(_port: u16) -> u32 {
    0xFFFF_FFFF
}

#[cfg(not(target_arch = "x86"))]
unsafe fn outl(_port: u16, _val: u32) {}

struct LiveVgaPio;

impl VgaPio for LiveVgaPio {
    #[inline]
    fn inb(&self, port: u16) -> u8 {
        unsafe { inb(port) }
    }

    #[inline]
    fn outb(&mut self, port: u16, val: u8) {
        unsafe { outb(port, val) }
    }
}

unsafe fn pci_read32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    let addr = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((dev as u32) << 11)
        | ((func as u32) << 8)
        | ((off as u32) & 0xFC);
    unsafe {
        outl(0xCF8, addr);
        inl(0xCFC)
    }
}

struct VbeState {
    pci: Option<TridentPciInfo>,
    mmio_lin: u32,
    lfb_mapped: bool,
    lfb_lin: u32,
    lfb_mapped_phys: u32,
    lfb_mapped_size: u32,
    mode: VbeModeDesc,
    trident: Trident2dEngine,
    hw_fault: bool,
    arena: VramArena,
    cursor: Option<CursorSession>,
    /// Tracked display start (op 0x14/0x15), as an LFB byte
    /// offset. The gets report tracked state, never a CRTC
    /// readback, so this field is the op's whole truth: it is
    /// reset by every lifecycle event that retires or replaces
    /// the mode (see `reset_core_state`).
    display_start: u32,
    /// Tracked DAC width in bits per primary (ops 0x18/0x19),
    /// reset to the standard VGA width at every mode set.
    dac_bits: u32,
    /// Tracked VBE/PM power state (ops 0x1E/0x1F), spec encoding.
    power_state: u32,
}

impl VbeState {
    const fn new() -> Self {
        Self {
            pci: None,
            mmio_lin: 0,
            lfb_mapped: false,
            lfb_lin: 0,
            lfb_mapped_phys: 0,
            lfb_mapped_size: 0,
            mode: VbeModeDesc::empty(),
            trident: Trident2dEngine::new(),
            hw_fault: false,
            arena: VramArena::new(),
            cursor: None,
            display_start: 0,
            dac_bits: DAC_RESET_BITS,
            power_state: VBE_PM_ON,
        }
    }

    /// Reset the Phase 4 tracked state to its mode-set defaults:
    /// display start 0 (a VBIOS mode set does the same to the
    /// hardware), DAC width back to the standard VGA 6 bits per
    /// primary (the spec's own reset rule), power state ON (a
    /// mode set restores the syncs). Called at every point that
    /// commits or retires a mode, so the tracked values can never
    /// describe a mode that is no longer in force.
    fn reset_core_state(&mut self) {
        self.display_start = 0;
        self.dac_bits = DAC_RESET_BITS;
        self.power_state = VBE_PM_ON;
    }

    fn clear_lfb_mapping(&mut self) -> Result<(), u32> {
        if self.lfb_mapped && unsafe { vbe_unmap_mmio(self.lfb_lin) } == 0 {
            return Err(VBE_ERR_MAP_FAILED);
        }
        self.lfb_mapped = false;
        self.lfb_lin = 0;
        self.lfb_mapped_phys = 0;
        self.lfb_mapped_size = 0;
        self.mode = VbeModeDesc::empty();
        self.reset_core_state();
        Ok(())
    }

    fn reset(&mut self) {
        // Unmap before zeroing: init calls reset on re-attach, and
        // simply dropping the linear addresses would leak the Jemm
        // reservations for the rest of the boot, because once the
        // fields are zeroed nothing remembers them well enough to
        // free them later.
        if self.lfb_mapped {
            let _ = unsafe { vbe_unmap_mmio(self.lfb_lin) };
        }
        if self.mmio_lin != 0 {
            let _ = unsafe { vbe_unmap_mmio(self.mmio_lin) };
        }
        self.pci = None;
        self.mmio_lin = 0;
        self.lfb_mapped = false;
        self.lfb_lin = 0;
        self.lfb_mapped_phys = 0;
        self.lfb_mapped_size = 0;
        self.mode = VbeModeDesc::empty();
        self.trident = Trident2dEngine::new();
        self.hw_fault = false;
        self.reset_core_state();
        // The session value is dropped unrestored: reset runs on
        // (re-)attach, where no live session can exist, and detach —
        // the path that can hold one — restores the registers
        // explicitly before it gets here.
        self.cursor = None;
        // Invalidate rather than replace the arena: its serial
        // counter must survive a detach/re-attach cycle, so a
        // handle issued before detach can never alias one issued
        // after the module comes back.
        self.arena.invalidate();
    }
}

struct SyncVbeState(UnsafeCell<VbeState>);
unsafe impl Sync for SyncVbeState {}

static VBE_STATE: SyncVbeState = SyncVbeState(UnsafeCell::new(VbeState::new()));

#[inline]
fn state() -> &'static mut VbeState {
    unsafe { &mut *VBE_STATE.0.get() }
}

/// Validate a caller buffer pointer.
/// - V86 (`is_pm32 == 0`): must reside strictly in conventional memory (`0x0500..=0x000A_0000`).
/// - PM32: only caller-owned conventional-memory bounce buffers are accepted until
///   DPMI selector translation and page validation are implemented.
/// Range checks alone do not prove ownership.
#[inline]
pub const fn is_valid_caller_buf(lin: u32, len: u32, _is_pm32: bool) -> bool {
    if lin < 0x0500 || len == 0 {
        return false;
    }
    match lin.checked_add(len) {
        Some(end) => end <= 0x000A_0000,
        None => false,
    }
}

/// Called from `DllMain` (`DLL_PROCESS_ATTACH`): probe PCI for Trident `1023:8820`
/// and map its BAR1 MMIO window if present. Does NOT enable MMIO bit 0 yet so BIOS
/// `INT 10h` VBE mode setting works cleanly prior to `SetLfb`.
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_init() -> u32 {
    let st = state();
    st.reset();
    let pci = trident_2d::probe_trident_pci_with(|b, d, f, o| unsafe { pci_read32(b, d, f, o) });
    if let Some(info) = pci {
        st.pci = Some(info);
        if info.mmio_bar1_phys != 0 {
            let mapped = unsafe { vbe_map_mmio(info.mmio_bar1_phys, TRIDENT_MMIO_PAGES) };
            st.mmio_lin = mapped;
        }
    }
    1
}

/// Silicon-proof state of the Phase 4 register routes, one flag
/// per capability family. A Phase 4 cap bit promises working ops
/// on real hardware, and the design's standing rule is that a bit
/// is set only for a route proven in the live, MMIO-enabled
/// state — never for a route that is merely written. In v1.3 no
/// route is proven yet (each family has its own silicon leg:
/// VBESTART, VBESCAN, VBEPAL, VBEPM), so every flag is false in
/// the shipped build and all five bits stay clear while the ops
/// themselves are implemented behind the designated primary
/// route (`core_regs::LegacyCoreRegs`) and host-tested against
/// its silicon model.
///
/// Each flag is a compile-time constant gated on a Cargo feature
/// (see the [features] table in this crate's Cargo.toml) rather
/// than a literal, because a silicon leg has to run against a
/// build that advertises the bit — clients key their expectation
/// sets on it — while the shipped build must stay dark. Gating
/// the constant makes the qualification build a flags-on build
/// of otherwise identical source, so a leg's verdict transfers
/// to the shipped source unchanged; when a family passes, its
/// feature moves into `default` and the bit ships.
const DISPLAY_START_ROUTE_PROVEN: bool = cfg!(feature = "qual-display-start");
const SCANLINE_ROUTE_PROVEN: bool = cfg!(feature = "qual-scanline");
const DAC_ROUTE_PROVEN: bool = cfg!(feature = "qual-dac");
const PALETTE_ROUTE_PROVEN: bool = cfg!(feature = "qual-palette");
const POWER_ROUTE_PROVEN: bool = cfg!(feature = "qual-power");

/// Silicon-proof state of the Phase 5 drawing families, under
/// the same discipline as the Phase 4 flags above: one Cargo
/// feature per family, the constant gates only the cap bit, and
/// the shipped build stays dark until the family's silicon leg
/// (VBEACCQ) passes. The families differ from Phase 4's in one
/// respect: their software paths are pixel-proven on host
/// against the scalar ROP3 reference, so what the leg proves is
/// the hardware path's identity with that definition — the GE's
/// ROP3 pass-through, its pattern anchoring, and its pattern
/// operand source for ternary blits.
const ROP3_ROUTE_PROVEN: bool = cfg!(feature = "qual-rop3");
const PATTERN_FILL_ROUTE_PROVEN: bool = cfg!(feature = "qual-pattern-fill");
const DRAW_LINE_ROUTE_PROVEN: bool = cfg!(feature = "qual-line");

/// Build a [`VbeCaps`] snapshot from the current JLM state.
fn build_caps(st: &VbeState) -> VbeCaps {
    let mut caps = VbeCaps::empty();
    caps.abi_version = FERRIC_VBE_ABI_VERSION;
    let mut flags = VBE_CAP_SW_2D | VBE_CAP_FILL_RECT | VBE_CAP_BIT_BLT | VBE_CAP_PM32_API | VBE_CAP_RGB555_SW | VBE_CAP_UPLOAD;
    if st.lfb_mapped && st.mode.width != 0 {
        flags |= VBE_CAP_LFB_MAPPED;
    }
    // The surface bit is configuration state, not a static property
    // of the build: it is advertised only while an arena is
    // configured for the active mode, so a client never has to
    // discover the fail-closed state by failing a CreateSurface.
    if st.arena.is_configured() {
        flags |= VBE_CAP_SURFACES;
    }
    // The cursor bit makes the same kind of promise, one level up:
    // a Trident is probed, a mode is active, the arena is
    // configured, and the driver-owned cursor reservation is
    // actually held at the flip-page pool's tail. A latched fault
    // suppresses it like the hardware 2D bit, since the cursor ops
    // answer HW_TIMEOUT while it is latched.
    if st.pci.is_some() && st.mode.width != 0 && !st.hw_fault
        && st.arena.is_configured() && st.arena.reserved_region().is_some()
    {
        flags |= VBE_CAP_HW_CURSOR;
    }
    // The Phase 4 family bits are configuration state like the
    // surface and cursor bits, with the proof gate on top (see
    // the *_ROUTE_PROVEN constants): the register families need
    // an active mode and no latched fault, the power family needs
    // only the probed controller it acts on.
    if st.mode.width != 0 && !st.hw_fault && DISPLAY_START_ROUTE_PROVEN {
        flags |= VBE_CAP_DISPLAY_START;
    }
    if st.mode.width != 0 && !st.hw_fault && SCANLINE_ROUTE_PROVEN {
        flags |= VBE_CAP_SCANLINE;
    }
    if st.mode.width != 0 && !st.hw_fault && DAC_ROUTE_PROVEN {
        flags |= VBE_CAP_DAC_FORMAT;
    }
    if st.mode.width != 0 && !st.hw_fault && PALETTE_ROUTE_PROVEN {
        flags |= VBE_CAP_PALETTE;
    }
    if st.pci.is_some() && POWER_ROUTE_PROVEN {
        flags |= VBE_CAP_POWER;
    }
    // The Phase 5 family bits carry the same proof gate (see
    // the Phase 5 *_ROUTE_PROVEN constants): an active mode and
    // no latched fault, like the register families.
    if st.mode.width != 0 && !st.hw_fault && ROP3_ROUTE_PROVEN {
        flags |= VBE_CAP_ROP3;
    }
    if st.mode.width != 0 && !st.hw_fault && PATTERN_FILL_ROUTE_PROVEN {
        flags |= VBE_CAP_PATTERN_FILL;
    }
    if st.mode.width != 0 && !st.hw_fault && DRAW_LINE_ROUTE_PROVEN {
        flags |= VBE_CAP_DRAW_LINE;
    }
    if let Some(info) = st.pci {
        caps.pci_vendor = info.vendor;
        caps.pci_device = info.device;
        caps.pci_rev = info.rev;
        caps.mmio_phys = info.mmio_bar1_phys;
    }
    // A latched hardware fault blocks every operation with
    // HW_TIMEOUT until ReleaseHw clears it, so caps must not keep
    // advertising the hardware backend: a client reading caps to
    // diagnose the fault would otherwise be told the engine is
    // ready when it is unusable.
    if st.mmio_lin != 0 && st.trident.is_hw_ready() && !st.hw_fault {
        flags |= VBE_CAP_HW_TRIDENT_2D;
        caps.accel_backend = VBE_ACCEL_TRIDENT_8820;
    } else {
        caps.accel_backend = VBE_ACCEL_SW;
    }
    caps.caps_flags = flags;
    caps.lfb_phys = st.mode.lfb_phys;
    caps.lfb_size = st.mode.lfb_size;
    caps.width = st.mode.width;
    caps.height = st.mode.height;
    caps.pitch = st.mode.pitch;
    caps.bpp = st.mode.bpp;
    caps
}

/// V86/PM32 API `AX=0x0001`: write [`VbeCaps`] into caller buffer at `out_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_caps(out_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(out_lin, VbeCaps::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let caps = build_caps(state());
    unsafe {
        core::ptr::write_unaligned(out_lin as *mut VbeCaps, caps);
    }
    VBE_OK
}

/// V86/PM32 API `AX=0x0002`: configure active VBE LFB mode from [`VbeModeDesc`] at `desc_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_set_lfb(desc_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(desc_lin, VbeModeDesc::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let desc = unsafe { core::ptr::read_unaligned(desc_lin as *const VbeModeDesc) };
    if let Err(code) = desc.validate() {
        return code;
    }

    let st = state();
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if st.trident.mmio_enabled {
        return VBE_ERR_BUSY;
    }
    // On the known Trident controller, do not map a caller-supplied address
    // outside the known framebuffer base. BAR length qualification is separate.
    if let Some(pci) = st.pci {
        if pci.lfb_bar0_phys == 0 || desc.lfb_phys != pci.lfb_bar0_phys {
            return VBE_ERR_INVALID_MODE;
        }
    }
    // Reuse existing mapping if physical base and mapped size already cover this mode.
    if !(st.lfb_mapped
        && st.lfb_mapped_phys == desc.lfb_phys
        && st.lfb_mapped_size >= desc.lfb_size)
    {
        if let Err(code) = st.clear_lfb_mapping() {
            return code;
        }
        let npages = (desc.lfb_size.saturating_add(4095)) >> 12;
        let mapped = unsafe { vbe_map_mmio(desc.lfb_phys, npages) };
        if mapped == 0 {
            return VBE_ERR_MAP_FAILED;
        }
        st.lfb_lin = mapped;
        st.lfb_mapped_phys = desc.lfb_phys;
        st.lfb_mapped_size = npages << 12;
        st.lfb_mapped = true;
    }

    // RGB555 has the same storage width as RGB565 but its hardware
    // engine format is not yet qualified. Keep both representations software-only.
    if st.mmio_lin != 0 && desc.bpp != 15 && !(desc.bpp == 16 && desc.red_shift == 10) {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        let mut pio = LiveVgaPio;
        if let Err(code) = st.trident.configure_mode(&mut bus, &mut pio, &desc) {
            if code != VBE_ERR_INVALID_MODE || st.trident.mmio_enabled {
                // The hardware faulted while taking the mode, so the
                // mode is not in force: keep the previously committed
                // mode, because caps and the software path must keep
                // describing the mode that is actually live instead
                // of one the hardware never accepted.
                st.hw_fault = true;
                return code;
            }
            // INVALID_MODE before MMIO was enabled means the GE
            // cannot encode this mode but the software engine can:
            // fall through and commit the mode for software use.
        }
    }
    // A successful SetLfb retires every surface: handles were
    // allocated against the previous mode's geometry and verified
    // arena region, neither of which holds for the new mode, so the
    // client re-runs ConfigureArena and creates fresh surfaces.
    // Every failure return above leaves the arena untouched, so a
    // failed reconfigure never destroys surfaces that are still
    // valid for the mode that remains in force. The cursor session
    // dies with the surfaces, registers restored first.
    teardown_cursor(st);
    st.arena.invalidate();
    st.mode = desc;
    // The new mode starts from the mode-set defaults for every
    // piece of Phase 4 tracked state (display start, DAC width,
    // power state): the VBIOS mode set the client just performed
    // reset the same facts in the hardware.
    st.reset_core_state();
    VBE_OK
}

/// V86/PM32 API `AX=0x0003`: solid-color rectangle fill from [`VbeFillReq`] at `req_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_fill_rect(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeFillReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeFillReq) };
    fill_rect_run(state(), &req)
}

/// The FillRect dispatch, shared by op 3 and op 0x21 (DrawLine,
/// whose requests normalize into fills before they get here):
/// fault and configuration gates, bounds, the GE attempt with
/// the software fallthrough.
fn fill_rect_run(st: &mut VbeState, req: &VbeFillReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if let Err(code) = req.validate_bounds(&st.mode) {
        return code;
    }
    if req.w == 0 || req.h == 0 {
        return VBE_OK;
    }

    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        match st.trident.fill_rect(&mut bus, &st.mode, req) {
            Ok(()) => return VBE_OK,
            Err(VBE_ERR_UNSUPPORTED) => {
                if let Err(code) = st.trident.sync(&mut bus) {
                    st.hw_fault = true;
                    return code;
                }
            }
            Err(code) => {
                if code == VBE_ERR_HW_TIMEOUT {
                    st.hw_fault = true;
                }
                return code;
            }
        }
    }

    let lfb =
        unsafe { core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.mode.lfb_size as usize) };
    match sw_2d::sw_fill_rect(lfb, &st.mode, req) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

/// V86/PM32 API `AX=0x0004`: screen-to-screen BitBLT from [`VbeBlitReq`] at `req_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_bit_blt(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeBlitReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeBlitReq) };
    let st = state();
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if let Err(code) = req.validate_bounds(&st.mode) {
        return code;
    }
    if req.w == 0 || req.h == 0 {
        return VBE_OK;
    }
    // A self-copy short-circuits only when the effective ROP is
    // SRCCOPY — the one byte under which skipping the operation
    // is the truth-table answer. Since v1.4 any other byte must
    // reach the engines and execute per-pixel (both engines make
    // the same distinction), and an out-of-range field must
    // reach them and be refused.
    if sw_2d::rop3_effective(req.rop, VBE_ROP_SRCCOPY as u8) == Some(VBE_ROP_SRCCOPY as u8)
        && req.src_x == req.dst_x
        && req.src_y == req.dst_y
    {
        return VBE_OK;
    }

    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        match st.trident.bit_blt(&mut bus, &st.mode, &req) {
            Ok(()) => return VBE_OK,
            Err(VBE_ERR_UNSUPPORTED) => {
                if let Err(code) = st.trident.sync(&mut bus) {
                    st.hw_fault = true;
                    return code;
                }
            }
            Err(code) => {
                if code == VBE_ERR_HW_TIMEOUT {
                    st.hw_fault = true;
                }
                return code;
            }
        }
    }

    let lfb =
        unsafe { core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.mode.lfb_size as usize) };
    match sw_2d::sw_bit_blt(lfb, &st.mode, &req) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

// ---------------------------------------------------------------------
// ABI v1.4 Phase 5 drawing ops (0x20-0x21). PatternFill expands a
// monochrome 8x8 pattern to two colours; DrawLine is the
// reference drivers' line — an axis-aligned 1-pixel fill — and
// nothing more. Both dispatch exactly like FillRect: fault and
// configuration gates, bounds, the GE attempt with the software
// fallthrough.
// ---------------------------------------------------------------------

fn pattern_fill_impl(st: &mut VbeState, req: &VbePatternFillReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    // The flag field is validated here as well as in both
    // engines, so an unknown flag is refused before any engine
    // or framebuffer is touched (the engines repeat the check
    // because they are also called directly).
    if req.flags & !VBE_PF_TRANSPARENT_BG != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if let Err(code) = req.validate_bounds(&st.mode) {
        return code;
    }
    if req.w == 0 || req.h == 0 {
        return VBE_OK;
    }

    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        match st.trident.pattern_fill(&mut bus, &st.mode, req) {
            Ok(()) => return VBE_OK,
            Err(VBE_ERR_UNSUPPORTED) => {
                if let Err(code) = st.trident.sync(&mut bus) {
                    st.hw_fault = true;
                    return code;
                }
            }
            Err(code) => {
                if code == VBE_ERR_HW_TIMEOUT {
                    st.hw_fault = true;
                }
                return code;
            }
        }
    }

    let lfb =
        unsafe { core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.mode.lfb_size as usize) };
    match sw_2d::sw_pattern_fill(lfb, &st.mode, req) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

fn draw_line_impl(st: &mut VbeState, req: &VbeDrawLineReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    // Normalization is the whole op: an axis-aligned request
    // becomes the 1-pixel fill that draws it (diagonals are
    // refused inside the conversion, documented there), and the
    // fill dispatch — bounds included — takes it from there.
    let fill = match req.to_fill_req() {
        Ok(fill) => fill,
        Err(code) => return code,
    };
    fill_rect_run(st, &fill)
}

/// V86/PM32 API `AX=0x0020`: monochrome pattern fill from [`VbePatternFillReq`] at `req_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_pattern_fill(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbePatternFillReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbePatternFillReq) };
    pattern_fill_impl(state(), &req)
}

/// V86/PM32 API `AX=0x0021`: axis-aligned line from [`VbeDrawLineReq`] at `req_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_draw_line(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeDrawLineReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeDrawLineReq) };
    draw_line_impl(state(), &req)
}

/// Negotiated upload: caller-owned conventional-memory header + inline pixels.
/// No nested pointers. Synchronize the engine before any CPU framebuffer write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_upload(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeUploadReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeUploadReq) };
    let st = state();
    if st.hw_fault { return VBE_ERR_HW_TIMEOUT; }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if let Err(code) = req.validate(&st.mode) { return code; }
    let total = VbeUploadReq::SIZE as u32 + req.payload_bytes;
    if !is_valid_caller_buf(req_lin, total, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    // The Rust source and destination slices must be disjoint, including
    // in the unlikely event a mapping service returned a low linear alias.
    let Some(lfb_end) = st.lfb_lin.checked_add(st.mode.lfb_size) else {
        return VBE_ERR_MAP_FAILED;
    };
    if st.lfb_lin < req_lin + total && req_lin < lfb_end {
        return VBE_ERR_MAP_FAILED;
    }
    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        if let Err(code) = st.trident.sync(&mut bus) {
            st.hw_fault = true;
            return code;
        }
    }
    let src = unsafe { core::slice::from_raw_parts((req_lin + VbeUploadReq::SIZE as u32) as *const u8, req.payload_bytes as usize) };
    let lfb = unsafe { core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.mode.lfb_size as usize) };
    match sw_2d::sw_upload(lfb, &st.mode, &req, src) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

// ---------------------------------------------------------------------
// ABI v1.1 surface ops (8-12). Handles are global to this one driver
// state: the ABI assumes a single client session owns the display at
// a time — the same assumption the mode and arena state already rest
// on — and there is deliberately no owner token. Any client that
// learns a handle can use it; a future multi-client revision must
// revisit that assumption explicitly rather than discover it.
// ---------------------------------------------------------------------

/// Backing logic for op 12 (ConfigureArena): verify the client's
/// firmware fields for the active mode and configure the arena.
///
/// The scanout reservation the offset is checked against is the
/// whole reserved image-page set: one page is the page-rounded
/// scanline size, and a mode reporting multiple image pages
/// reserves through its last flip page, because a flip can display
/// any of them. The region must also end inside the page-rounded
/// mapped size. Any inconsistency is a configuration failure and
/// leaves the previous configuration — and its surfaces — intact.
fn configure_arena_impl(st: &mut VbeState, req: &VbeConfigureArenaReq) -> u32 {
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if req.image_pages == 0 {
        return VBE_ERR_INVALID_MODE;
    }
    let Some(page_bytes) = st.mode.pitch.checked_mul(st.mode.height as u32) else {
        return VBE_ERR_INVALID_MODE;
    };
    let Some(page_rounded) = page_bytes.checked_add(4095) else {
        return VBE_ERR_INVALID_MODE;
    };
    let page_rounded = page_rounded & !4095;
    let Some(scanout_reserved) = page_rounded.checked_mul(req.image_pages as u32) else {
        return VBE_ERR_INVALID_MODE;
    };
    // Pre-validate with the arena's own rules: a failed configure
    // must change nothing at all — in particular it must not tear
    // down the cursor session — while a successful one invalidates
    // the arena, so the session living in it has to be restored
    // first, before its image region can be handed out again.
    if let Err(code) = st.arena.validate_configure(
        scanout_reserved,
        req.offscreen_offset,
        req.offscreen_size,
        st.lfb_mapped_size,
    ) {
        return code;
    }
    teardown_cursor(st);
    match st.arena.configure(
        scanout_reserved,
        req.offscreen_offset,
        req.offscreen_size,
        st.lfb_mapped_size,
    ) {
        Ok(()) => {
            // Hold the driver-owned cursor reservation at the tail
            // of the flip-page pool, before any client surface
            // exists. It cannot come from the fresh arena itself:
            // the arena starts after the last flip page, which for
            // a mode whose pages fill the aperture is above the
            // cursor limit, so an arena-sourced reservation could
            // never land under it (proven on silicon: VCURQ2.LOG,
            // PLAN.md Phase 3). If the pool cannot hold it under
            // the limit the arena still serves surfaces; the cursor
            // cap bit simply stays clear and CursorAcquire reports
            // NOT_CONFIGURED.
            let _ = st.arena.reserve_scanout_tail(
                scanout_reserved,
                CURSOR_BYTES as u32,
                CURSOR_ALIGNMENT,
                CURSOR_LIMIT,
            );
            VBE_OK
        }
        Err(code) => code,
    }
}

/// End the held cursor session, if any: hide and restore the saved
/// CRTC registers through the given bus. Every path that retires
/// the mode or the arena funnels through here, and it always runs
/// BEFORE the arena invalidation that releases the cursor's image
/// region — the hardware must never be left displaying an image
/// whose backing the driver has stopped holding, because the next
/// mode's scanout is free to reuse those bytes.
fn teardown_cursor_with<B: CursorRegs>(st: &mut VbeState, bus: &mut B) {
    if let Some(mut session) = st.cursor.take() {
        session.teardown(bus);
    }
}

/// [`teardown_cursor_with`] over the live legacy CRTC ports.
fn teardown_cursor(st: &mut VbeState) {
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    teardown_cursor_with(st, &mut regs);
}

/// Backing logic for op 8 (CreateSurface). `req.handle` is zeroed
/// on entry and filled on success, so the wrapper can write the
/// request block back on every outcome.
fn create_surface_impl(st: &mut VbeState, req: &mut VbeCreateSurfaceReq) -> u32 {
    req.handle = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.mode.width == 0 || !st.arena.is_configured() {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if req.flags != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    match st.arena.allocate_scanlines(&st.mode, req.width, req.height) {
        Ok(handle) => {
            req.handle = handle.to_abi();
            VBE_OK
        }
        Err(code) => code,
    }
}

/// Backing logic for op 9 (DestroySurface).
fn destroy_surface_impl(st: &mut VbeState, req: &VbeDestroySurfaceReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    match st.arena.free(SurfaceHandle::from_abi(req.handle)) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

/// Backing logic for op 10 (BlitSurface).
fn blit_surface_impl(st: &mut VbeState, req: &VbeBlitSurfaceReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    let handle = SurfaceHandle::from_abi(req.handle);
    // Resolve the handle before any geometry work: a dead handle is
    // reported as such even when the rectangle is also wrong, and no
    // path below may write on behalf of a surface that does not exist.
    if let Err(code) = st.arena.get(handle) {
        return code;
    }
    let blit = req.to_blit_req();
    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        match st.trident.blit_cached(&mut bus, &st.mode, &st.arena, handle, &blit) {
            Ok(()) => return VBE_OK,
            Err(VBE_ERR_UNSUPPORTED) => {
                // The engine's planner cannot serve this blit (its
                // own limits, not a client error): sync it and fall
                // through to the software path, which must produce
                // pixel-identical output.
                if let Err(code) = st.trident.sync(&mut bus) {
                    st.hw_fault = true;
                    return code;
                }
            }
            Err(code) => {
                if code == VBE_ERR_HW_TIMEOUT {
                    st.hw_fault = true;
                }
                return code;
            }
        }
    }
    let lfb =
        unsafe { core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.lfb_mapped_size as usize) };
    match st.arena.blit_to_visible(handle, lfb, &st.mode, &blit) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

/// Validation half of op 11 (UploadSurface), split from the write
/// half so the wrapper can bound the caller's packet before slicing
/// it — the same ordering the visible upload uses. Resolves the
/// handle before the rectangle: a stale handle is reported before
/// the payload is validated or read, and nothing is written.
fn upload_surface_validate(
    st: &VbeState,
    req: &VbeUploadSurfaceReq,
) -> Result<vram_arena::Surface, u32> {
    if st.hw_fault {
        return Err(VBE_ERR_HW_TIMEOUT);
    }
    if !st.lfb_mapped || st.lfb_lin == 0 || st.mode.width == 0 {
        return Err(VBE_ERR_NOT_CONFIGURED);
    }
    let surface = st.arena.get(SurfaceHandle::from_abi(req.handle))?;
    req.validate(surface.width, surface.height, surface.pixel_bytes as u32)?;
    Ok(surface)
}

/// Write half of op 11: the packet is validated, so synchronize the
/// engine and copy the payload into the surface.
fn upload_surface_write(st: &mut VbeState, req: &VbeUploadSurfaceReq, payload: &[u8]) -> u32 {
    if payload.len() != req.payload_bytes as usize {
        return VBE_ERR_INVALID_RECT;
    }
    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        if let Err(code) = st.trident.sync(&mut bus) {
            st.hw_fault = true;
            return code;
        }
    }
    let lfb =
        unsafe { core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.lfb_mapped_size as usize) };
    match st.arena.upload_rect(
        SurfaceHandle::from_abi(req.handle),
        lfb,
        req.x, req.y, req.w, req.h,
        payload,
    ) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

/// V86/PM32 API `AX=0x000C`: verify the firmware offscreen fields
/// for the active mode and configure the surface arena.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_configure_arena(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeConfigureArenaReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeConfigureArenaReq) };
    configure_arena_impl(state(), &req)
}

/// V86/PM32 API `AX=0x0008`: allocate an offscreen surface. The
/// request block is the return channel for the handle (0 on
/// failure), so it is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_create_surface(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeCreateSurfaceReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeCreateSurfaceReq) };
    let code = create_surface_impl(state(), &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeCreateSurfaceReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x0009`: release a surface handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_destroy_surface(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeDestroySurfaceReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeDestroySurfaceReq) };
    destroy_surface_impl(state(), &req)
}

/// V86/PM32 API `AX=0x000A`: present a surface rectangle onto the
/// visible surface.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_blit_surface(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeBlitSurfaceReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeBlitSurfaceReq) };
    blit_surface_impl(state(), &req)
}

/// V86/PM32 API `AX=0x000B`: upload packed pixels into an offscreen
/// surface (op 7 with a surface destination).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_upload_surface(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeUploadSurfaceReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeUploadSurfaceReq) };
    let st = state();
    // Validate before bounding the packet: afterwards payload_bytes
    // is known to be consistent and capped, so the total below
    // cannot wrap.
    if let Err(code) = upload_surface_validate(st, &req) {
        return code;
    }
    let total = VbeUploadSurfaceReq::SIZE as u32 + req.payload_bytes;
    if !is_valid_caller_buf(req_lin, total, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    // The Rust source and destination slices must be disjoint, as
    // with the visible upload.
    let Some(lfb_end) = st.lfb_lin.checked_add(st.lfb_mapped_size) else {
        return VBE_ERR_MAP_FAILED;
    };
    if st.lfb_lin < req_lin + total && req_lin < lfb_end {
        return VBE_ERR_MAP_FAILED;
    }
    let src = unsafe {
        core::slice::from_raw_parts(
            (req_lin + VbeUploadSurfaceReq::SIZE as u32) as *const u8,
            req.payload_bytes as usize,
        )
    };
    upload_surface_write(st, &req, src)
}

// ---------------------------------------------------------------------
// ABI v1.2 hardware cursor ops (0x0D-0x13). The session is global
// single-client state like everything else in this provider (see
// the v1.1 note): no owner token, and its image backing is the
// driver-owned reserved region at the flip-page pool's tail,
// whose offset never crosses the ABI — a client can neither
// address the region nor free it.
// ---------------------------------------------------------------------

/// Backing logic for op 0x0D (CursorAcquire).
fn cursor_acquire_impl<B: CursorRegs>(
    st: &mut VbeState,
    bus: &mut B,
    mapped: &mut [u8],
    req: &VbeCursorAcquireReq,
    image: &[u8],
) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if !st.lfb_mapped || st.mode.width == 0 || !st.arena.is_configured() {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    if st.cursor.is_some() {
        return VBE_ERR_BUSY;
    }
    match CursorSession::acquire(
        bus, &st.arena, mapped, st.mode.width, st.mode.height, st.mode.bpp, image,
    ) {
        Ok(mut session) => {
            session.set_colors(bus, req.fg, req.bg);
            st.cursor = Some(session);
            VBE_OK
        }
        Err(code) => code,
    }
}

/// Backing logic for op 0x0E (CursorSetImage).
fn cursor_set_image_impl<B: CursorRegs>(
    st: &mut VbeState,
    bus: &mut B,
    mapped: &mut [u8],
    req: &VbeCursorSetImageReq,
    image: &[u8],
) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    let Some(session) = st.cursor.as_mut() else {
        return VBE_ERR_NOT_CONFIGURED;
    };
    match session.set_image(bus, &st.arena, mapped, image) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
}

/// Backing logic for op 0x0F (CursorSetColors).
fn cursor_set_colors_impl<B: CursorRegs>(st: &mut VbeState, bus: &mut B, req: &VbeCursorColorsReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    let Some(session) = st.cursor.as_mut() else {
        return VBE_ERR_NOT_CONFIGURED;
    };
    session.set_colors(bus, req.fg, req.bg);
    VBE_OK
}

/// Backing logic for op 0x10 (CursorMove).
fn cursor_move_impl<B: CursorRegs>(st: &mut VbeState, bus: &mut B, req: &VbeCursorMoveReq) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    let Some(session) = st.cursor.as_mut() else {
        return VBE_ERR_NOT_CONFIGURED;
    };
    session.position(bus, req.x, req.y);
    VBE_OK
}

/// Backing logic for op 0x11 (CursorShow).
fn cursor_show_impl<B: CursorRegs>(st: &mut VbeState, bus: &mut B) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    let Some(session) = st.cursor.as_mut() else {
        return VBE_ERR_NOT_CONFIGURED;
    };
    session.show(bus);
    VBE_OK
}

/// Backing logic for op 0x12 (CursorHide).
fn cursor_hide_impl<B: CursorRegs>(st: &mut VbeState, bus: &mut B) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    let Some(session) = st.cursor.as_mut() else {
        return VBE_ERR_NOT_CONFIGURED;
    };
    session.hide(bus);
    VBE_OK
}

/// Backing logic for op 0x13 (CursorRelease). Deliberately not
/// gated on the latched hardware fault: release is the recovery
/// path, and the register restore has to stay possible while a
/// fault is latched, or a held session could only be cleared by
/// unloading the module.
fn cursor_release_impl<B: CursorRegs>(st: &mut VbeState, bus: &mut B) -> u32 {
    let Some(mut session) = st.cursor.take() else {
        return VBE_ERR_NOT_CONFIGURED;
    };
    session.teardown(bus);
    VBE_OK
}

/// Synchronize the GE before a CPU write into VRAM, exactly as the
/// upload ops do; a timeout latches the fault.
fn sync_ge_before_cpu_write(st: &mut VbeState) -> Result<(), u32> {
    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        if let Err(code) = st.trident.sync(&mut bus) {
            st.hw_fault = true;
            return Err(code);
        }
    }
    Ok(())
}

/// The mapped LFB as a slice, or an empty slice when no mode is
/// mapped — the cursor impls report NOT_CONFIGURED before touching
/// it in that state, and forming a slice over an unmapped base
/// would be invalid even if it were never read.
fn mapped_lfb_slice(st: &VbeState) -> &'static mut [u8] {
    if st.lfb_mapped && st.lfb_lin != 0 {
        unsafe {
            core::slice::from_raw_parts_mut(st.lfb_lin as *mut u8, st.lfb_mapped_size as usize)
        }
    } else {
        &mut []
    }
}

/// Validate the packet half of a cursor image op: the whole packet
/// (header + fixed-size image) must be a valid caller buffer and
/// disjoint from the LFB mapping, as with the upload ops.
fn cursor_packet_check(st: &VbeState, req_lin: u32, total: u32, is_pm32: u32) -> Result<(), u32> {
    if !is_valid_caller_buf(req_lin, total, is_pm32 != 0) {
        return Err(VBE_ERR_INVALID_PTR);
    }
    if st.lfb_mapped {
        let Some(lfb_end) = st.lfb_lin.checked_add(st.lfb_mapped_size) else {
            return Err(VBE_ERR_MAP_FAILED);
        };
        if st.lfb_lin < req_lin + total && req_lin < lfb_end {
            return Err(VBE_ERR_MAP_FAILED);
        }
    }
    Ok(())
}

/// V86/PM32 API `AX=0x000D`: acquire the hardware cursor session
/// (colours + inline image). Starts hidden.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_cursor_acquire(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeCursorAcquireReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeCursorAcquireReq) };
    let total = VbeCursorAcquireReq::SIZE as u32 + VBE_CURSOR_IMAGE_BYTES;
    let st = state();
    if let Err(code) = cursor_packet_check(st, req_lin, total, is_pm32) {
        return code;
    }
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if let Err(code) = sync_ge_before_cpu_write(st) {
        return code;
    }
    let image = unsafe {
        core::slice::from_raw_parts(
            (req_lin + VbeCursorAcquireReq::SIZE as u32) as *const u8,
            VBE_CURSOR_IMAGE_BYTES as usize,
        )
    };
    let mapped = mapped_lfb_slice(st);
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_acquire_impl(st, &mut regs, mapped, &req, image)
}

/// V86/PM32 API `AX=0x000E`: replace the held session's cursor image.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_cursor_set_image(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeCursorSetImageReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeCursorSetImageReq) };
    let total = VbeCursorSetImageReq::SIZE as u32 + VBE_CURSOR_IMAGE_BYTES;
    let st = state();
    if let Err(code) = cursor_packet_check(st, req_lin, total, is_pm32) {
        return code;
    }
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if let Err(code) = sync_ge_before_cpu_write(st) {
        return code;
    }
    let image = unsafe {
        core::slice::from_raw_parts(
            (req_lin + VbeCursorSetImageReq::SIZE as u32) as *const u8,
            VBE_CURSOR_IMAGE_BYTES as usize,
        )
    };
    let mapped = mapped_lfb_slice(st);
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_set_image_impl(st, &mut regs, mapped, &req, image)
}

/// V86/PM32 API `AX=0x000F`: replace the held session's colours.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_cursor_set_colors(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeCursorColorsReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeCursorColorsReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_set_colors_impl(st, &mut regs, &req)
}

/// V86/PM32 API `AX=0x0010`: move the cursor (post-hotspot top-left).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_cursor_move(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeCursorMoveReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeCursorMoveReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_move_impl(st, &mut regs, &req)
}

/// V86/PM32 API `AX=0x0011`: show the cursor at its last position.
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_cursor_show() -> u32 {
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_show_impl(st, &mut regs)
}

/// V86/PM32 API `AX=0x0012`: hide the cursor, keeping the session.
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_cursor_hide() -> u32 {
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_hide_impl(st, &mut regs)
}

/// V86/PM32 API `AX=0x0013`: release the cursor session, restoring
/// the saved CRTC cursor registers.
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_cursor_release() -> u32 {
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCursorRegs(&mut pio);
    cursor_release_impl(st, &mut regs)
}

// ---------------------------------------------------------------------
// ABI v1.3 core ops (0x14-0x1F): the VBE core functions as private
// ops (display start, scanline length, DAC format, palette data,
// window control, current mode, power states). All register access
// goes through core_regs::CoreRegs — the LegacyCursorRegs pattern
// generalised, per the Phase 4 design — and the gets report
// provider-tracked state, never register readback. No Phase 4 op
// is a recovery path, so all of them answer HW_TIMEOUT while the
// hardware fault latch is set (unlike cursor release, Phase 3).
// The register families are also gated on a probed Trident: the
// extension registers they program are Trident registers, and on
// a provider without the chip the ops refuse UNSUPPORTED, the
// same answer CursorAcquire gives there. WindowControl and
// GetCurrentMode are chip-independent (a spec failure and a state
// echo), and the power family is gated on the chip instead of
// the mode, as its design section prescribes.
// ---------------------------------------------------------------------

/// Backing logic for op 0x14 (SetDisplayStart).
fn set_display_start_impl<B: CoreRegs>(
    st: &mut VbeState,
    regs: &mut B,
    req: &VbeSetDisplayStartReq,
) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    // SCHEDULED is reserved-must-be-zero in v1.3 (Decision 5):
    // the flag is named and refused on its own so the refusal
    // survives any future widening of the known-flags mask.
    if req.flags & VBE_DS_SCHEDULED != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    // Every other bit except WAIT is undefined: a flags
    // violation under the ops 8/12 precedent.
    if req.flags & !VBE_DS_WAIT != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    // Validation, all before any register write: the offset must
    // be aligned to the start-address granularity, fit the 20-bit
    // register field, and leave a full page (at the logical pitch,
    // if a scanline set has changed it) inside the mapped LFB —
    // the spec's rule that a start which does not leave a full
    // page available fails with no changes made.
    if req.offset % START_UNIT_BYTES != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    let units = req.offset / START_UNIT_BYTES;
    if units > START_MAX_UNITS {
        return VBE_ERR_INVALID_RECT;
    }
    let Some(frame) = st.mode.pitch.checked_mul(st.mode.height as u32) else {
        return VBE_ERR_INVALID_RECT;
    };
    let Some(end) = req.offset.checked_add(frame) else {
        return VBE_ERR_INVALID_RECT;
    };
    if end > st.lfb_mapped_size {
        return VBE_ERR_INVALID_RECT;
    }
    // The cursor-reservation obligation inherited from the Phase 3
    // amendment: while the driver holds the cursor image region at
    // the flip-pool tail, a start whose visible frame reaches the
    // page containing that region would scan the cursor image out
    // as picture data — and displaying that page is precisely what
    // the reservation's placement assumes no operation will do
    // (see reserve_scanout_tail). Refuse it here, in validation,
    // so the refusal changes nothing, tracked start included. The
    // page is the page-rounded frame, the accounting
    // ConfigureArena reserves by; the span covers the region's
    // whole extent in case it ever straddles a page boundary.
    // Pitch adoption invalidates the arena, so a held reservation
    // always pairs with the geometry it was placed under.
    if let Some(region) = st.arena.reserved_region() {
        let page = frame.saturating_add(4095) & !4095;
        if page != 0 {
            let region_end = region.offset.saturating_add(region.length);
            let span_start = region.offset / page * page;
            let span_end = region_end.saturating_sub(1) / page * page + page;
            if req.offset < span_end && span_start < end {
                return VBE_ERR_INVALID_RECT;
            }
        }
    }
    // Sync the GE before programming, so a flip never races an
    // in-flight blit; then the WAIT form polls for retrace, with
    // no change made if retrace never comes.
    if let Err(code) = sync_ge_before_cpu_write(st) {
        return code;
    }
    if req.flags & VBE_DS_WAIT != 0 && !regs.wait_retrace() {
        return VBE_ERR_HW_TIMEOUT;
    }
    regs.set_display_start(units);
    st.display_start = req.offset;
    VBE_OK
}

/// Backing logic for op 0x15 (GetDisplayStart).
fn get_display_start_impl(st: &VbeState, req: &mut VbeGetDisplayStartReq) -> u32 {
    req.offset = 0;
    req.pending_offset = 0;
    req.flip_pending = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    req.offset = st.display_start;
    // pending_offset / flip_pending stay 0: the scheduled form is
    // not implemented in v1.3, so no flip can be pending.
    VBE_OK
}

/// Backing logic for op 0x16 (SetScanlineLength). The request
/// block is the return channel for the actuals (the CreateSurface
/// handle precedent), so they are zeroed on entry and filled on
/// success; the wrapper writes the block back on every outcome.
fn set_scanline_impl<B: CoreRegs, C: CursorRegs>(
    st: &mut VbeState,
    regs: &mut B,
    cursor_regs: &mut C,
    req: &mut VbeSetScanlineReq,
) -> u32 {
    req.actual_bytes = 0;
    req.actual_pixels = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.flags & !VBE_SL_BYTES != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    let Some(bytes_pp) = st.mode.bytes_per_pixel() else {
        return VBE_ERR_INVALID_MODE;
    };
    if req.requested == 0 {
        return VBE_ERR_INVALID_RECT;
    }
    // A request so large the byte conversion wraps is beyond the
    // hardware's capability by any measure: UNSUPPORTED, the
    // AH=02h analogue, like a request past the register maximum.
    let want_bytes = if req.flags & VBE_SL_BYTES != 0 {
        req.requested
    } else {
        let Some(bytes) = req.requested.checked_mul(bytes_pp) else {
            return VBE_ERR_UNSUPPORTED;
        };
        bytes
    };
    if want_bytes > SCANLINE_MAX_BYTES {
        return VBE_ERR_UNSUPPORTED;
    }
    // The spec's rounding rule: the selected value is the smallest
    // representable pitch that accommodates the request, and the
    // CRTC granularity rounds up.
    let actual = (want_bytes + SCANLINE_GRANULARITY - 1) & !(SCANLINE_GRANULARITY - 1);
    // SetLfb's validation applied to the adopted pitch: it must
    // cover the visible line, and a full page at the new pitch
    // must fit the mode's declared aperture — every drawing op
    // addresses through mode.pitch into a buffer that long, so an
    // adopted pitch whose page overruns it would leave the
    // provider in a state its own ops cannot serve.
    let Some(min_pitch) = (st.mode.width as u32).checked_mul(bytes_pp) else {
        return VBE_ERR_INVALID_MODE;
    };
    if actual < min_pitch {
        return VBE_ERR_INVALID_RECT;
    }
    let Some(page) = actual.checked_mul(st.mode.height as u32) else {
        return VBE_ERR_UNSUPPORTED;
    };
    if page > st.mode.lfb_size {
        return VBE_ERR_UNSUPPORTED;
    }
    // Everything above is validation: a failed set changes
    // nothing, surfaces and cursor session included. From here
    // the set succeeds.
    if let Err(code) = sync_ge_before_cpu_write(st) {
        return code;
    }
    regs.set_scanline_offset(actual / SCANLINE_GRANULARITY);
    let mut new_mode = st.mode;
    new_mode.pitch = actual;
    if st.mmio_lin != 0 {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        st.trident.reprogram_pitch(&mut bus, &new_mode);
    }
    // Adoption is a mode change: the cursor session dies with the
    // arena invalidation, registers restored first, in the
    // established teardown order.
    teardown_cursor_with(st, cursor_regs);
    st.arena.invalidate();
    st.mode = new_mode;
    // The old start's arithmetic was in the old pitch.
    st.display_start = 0;
    req.actual_bytes = actual;
    req.actual_pixels = actual / bytes_pp;
    VBE_OK
}

/// Backing logic for op 0x17 (GetScanlineLength).
fn get_scanline_impl(st: &VbeState, req: &mut VbeGetScanlineReq) -> u32 {
    req.bytes_per_scanline = 0;
    req.pixels_per_scanline = 0;
    req.max_bytes = 0;
    req.max_pixels = 0;
    req.max_lines = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    let Some(bytes_pp) = st.mode.bytes_per_pixel() else {
        return VBE_ERR_INVALID_MODE;
    };
    req.bytes_per_scanline = st.mode.pitch;
    req.pixels_per_scanline = st.mode.pitch / bytes_pp;
    req.max_bytes = SCANLINE_MAX_BYTES;
    req.max_pixels = SCANLINE_MAX_BYTES / bytes_pp;
    req.max_lines = if st.mode.pitch != 0 {
        st.lfb_mapped_size / st.mode.pitch
    } else {
        0
    };
    VBE_OK
}

/// Backing logic for op 0x18 (SetDacFormat). The actual width is
/// zeroed on entry and filled on success; the wrapper writes the
/// block back on every outcome.
fn set_dac_format_impl<B: CoreRegs>(
    st: &mut VbeState,
    regs: &mut B,
    req: &mut VbeSetDacFormatReq,
) -> u32 {
    req.actual_bits = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    // The spec's AH=03h rule: in a direct-colour mode the DAC is
    // bypassed for display and the format function is invalid.
    if st.mode.bpp > 8 {
        return VBE_ERR_INVALID_MODE;
    }
    if req.desired_bits == 0 {
        return VBE_ERR_INVALID_RECT;
    }
    // The spec's selection rule: the next lower width the hardware
    // is capable of. The capability set on this DAC family is the
    // reset width and, on a switchable route, 8; a request below
    // the reset width selects the floor, and the write-back
    // reports the truth either way.
    let actual = if req.desired_bits >= 8 && regs.dac_max_bits() >= 8 {
        8
    } else {
        DAC_RESET_BITS
    };
    regs.set_dac_width(actual);
    st.dac_bits = actual;
    req.actual_bits = actual;
    VBE_OK
}

/// Backing logic for op 0x19 (GetDacFormat).
fn get_dac_format_impl<B: CoreRegs>(st: &VbeState, regs: &B, req: &mut VbeGetDacFormatReq) -> u32 {
    req.actual_bits = 0;
    req.switchable = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if st.pci.is_none() {
        return VBE_ERR_UNSUPPORTED;
    }
    req.actual_bits = st.dac_bits;
    req.switchable = if regs.dac_max_bits() > DAC_RESET_BITS { 1 } else { 0 };
    VBE_OK
}

/// Validation half of op 0x1A (SetPaletteData), split from the
/// write half so the wrapper can bound the caller's packet before
/// slicing it — the same ordering the upload ops use.
fn palette_data_validate(st: &VbeState, req: &VbeSetPaletteDataReq) -> Result<(), u32> {
    if st.hw_fault {
        return Err(VBE_ERR_HW_TIMEOUT);
    }
    if req.reserved != 0 {
        return Err(VBE_ERR_INVALID_RECT);
    }
    if req.flags & !(VBE_PAL_SECONDARY | VBE_PAL_WAIT_RETRACE) != 0 {
        return Err(VBE_ERR_INVALID_RECT);
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return Err(VBE_ERR_NOT_CONFIGURED);
    }
    if st.pci.is_none() {
        return Err(VBE_ERR_UNSUPPORTED);
    }
    // The secondary palette does not exist on this hardware: the
    // AH=02h analogue the spec prescribes for exactly this case.
    if req.flags & VBE_PAL_SECONDARY != 0 {
        return Err(VBE_ERR_UNSUPPORTED);
    }
    if req.count == 0 || req.first as u32 + req.count as u32 > 256 {
        return Err(VBE_ERR_INVALID_RECT);
    }
    if req.payload_bytes != req.count as u32 * 4 {
        return Err(VBE_ERR_INVALID_RECT);
    }
    Ok(())
}

/// Write half of op 0x1A: the packet is validated, so honour the
/// retrace wait and load the DAC.
fn set_palette_data_write<B: CoreRegs>(
    regs: &mut B,
    req: &VbeSetPaletteDataReq,
    payload: &[u8],
) -> u32 {
    if payload.len() != req.payload_bytes as usize {
        return VBE_ERR_INVALID_RECT;
    }
    if req.flags & VBE_PAL_WAIT_RETRACE != 0 && !regs.wait_retrace() {
        return VBE_ERR_HW_TIMEOUT;
    }
    regs.write_palette(req.first, payload);
    VBE_OK
}

/// Backing logic for op 0x1B (GetPaletteData): allocated in v1.3
/// but not implemented (Decision 6). The refusal is unconditional
/// for the whole v1.3 minor — the refusal VBE 3.0 expressly
/// permits for this function — and a later minor implements the
/// get under this same opcode once the DAC readback route is
/// proven on silicon.
fn get_palette_data_impl(st: &VbeState) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    VBE_ERR_UNSUPPORTED
}

/// Backing logic for op 0x1C (WindowControl).
fn window_control_impl(st: &VbeState) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    // Every mode this provider serves is an LFB mode, and the
    // spec is unusually direct about this function there: it
    // "must fail with completion code AH=03h". The op exists so a
    // spec-written client gets that answer — "windows are invalid
    // in this mode", which it branches on — instead of the
    // dispatcher's generic unsupported, which would tell it the
    // provider has no window function at all. No state is read or
    // written either way.
    VBE_ERR_INVALID_MODE
}

/// Backing logic for op 0x1D (GetCurrentMode).
fn get_current_mode_impl(st: &VbeState, req: &mut VbeGetCurrentModeReq) -> u32 {
    req.mode = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if !st.lfb_mapped || st.mode.width == 0 {
        return VBE_ERR_NOT_CONFIGURED;
    }
    // The registered number verbatim in the low 14 bits; bit 14
    // always set (every provider mode is an LFB mode) and bit 15
    // always set (SetLfb never clears display memory — claiming
    // the VBIOS's clear, which the provider did not witness,
    // would be exactly the overclaim the spec's caveat warns
    // about).
    req.mode = (st.mode.mode_num as u32 & 0x3FFF) | 0xC000;
    VBE_OK
}

/// Backing logic for op 0x1E (SetPowerState). `proven` is the
/// provider's route-proof flag (POWER_ROUTE_PROVEN in the live
/// wrappers): the supported mask is proof-derived — an unproven
/// state is an unsupported state — because this family's failure
/// mode is a dark screen, and its silicon leg is attended by
/// design. Host tests pass true against the model route to prove
/// the round-trip the leg will exercise.
fn set_power_state_impl<B: CoreRegs>(
    st: &mut VbeState,
    regs: &mut B,
    proven: bool,
    req: &VbeSetPowerStateReq,
) -> u32 {
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if req.reserved != 0 {
        return VBE_ERR_INVALID_RECT;
    }
    if st.pci.is_none() {
        return VBE_ERR_NOT_CONFIGURED;
    }
    if !matches!(
        req.state,
        VBE_PM_ON | VBE_PM_STANDBY | VBE_PM_SUSPEND | VBE_PM_OFF | VBE_PM_REDUCED_ON
    ) {
        return VBE_ERR_INVALID_RECT;
    }
    // Re-selecting the current state changes nothing and touches
    // no register: in particular ON-on-ON succeeds without going
    // near the unproven route, since ON is the only state
    // reachable in v1.3 and the display is on by construction.
    if req.state == st.power_state {
        return VBE_OK;
    }
    if req.state != VBE_PM_ON {
        let mask = if proven { regs.power_supported_mask() } else { 0 };
        let bit = match req.state {
            VBE_PM_STANDBY => 1 << 0,
            VBE_PM_SUSPEND => 1 << 1,
            VBE_PM_OFF => 1 << 2,
            _ => 1 << 3,
        };
        if mask & bit == 0 {
            return VBE_ERR_UNSUPPORTED;
        }
    }
    regs.set_power_state(req.state);
    st.power_state = req.state;
    VBE_OK
}

/// Backing logic for op 0x1F (GetPowerState).
fn get_power_state_impl<B: CoreRegs>(
    st: &VbeState,
    regs: &B,
    proven: bool,
    req: &mut VbeGetPowerStateReq,
) -> u32 {
    req.supported_mask = 0;
    req.current_state = 0;
    req.pm_version = 0;
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if st.pci.is_none() {
        return VBE_ERR_NOT_CONFIGURED;
    }
    // The mask reports what the route has proven, not what it can
    // encode: in v1.3 that is nothing, and the route's encoding
    // table appears here only once its silicon leg has passed.
    req.supported_mask = if proven { regs.power_supported_mask() } else { 0 };
    req.current_state = st.power_state;
    req.pm_version = VBE_PM_VERSION;
    VBE_OK
}

/// V86/PM32 API `AX=0x0014`: set the display start by LFB byte offset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_set_display_start(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeSetDisplayStartReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeSetDisplayStartReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCoreRegs::new(&mut pio);
    set_display_start_impl(st, &mut regs, &req)
}

/// V86/PM32 API `AX=0x0015`: read the tracked display start. The
/// request block is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_display_start(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeGetDisplayStartReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeGetDisplayStartReq) };
    let code = get_display_start_impl(state(), &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeGetDisplayStartReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x0016`: set the logical scanline length,
/// adopting it as the mode pitch. The request block carries the
/// actuals back, so it is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_set_scanline(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeSetScanlineReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeSetScanlineReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCoreRegs::new(&mut pio);
    let mut pio2 = LiveVgaPio;
    let mut cursor_regs = LegacyCursorRegs(&mut pio2);
    let code = set_scanline_impl(st, &mut regs, &mut cursor_regs, &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeSetScanlineReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x0017`: read the scanline lengths. The
/// request block is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_scanline(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeGetScanlineReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeGetScanlineReq) };
    let code = get_scanline_impl(state(), &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeGetScanlineReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x0018`: set the DAC width. The request block
/// carries the selected width back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_set_dac_format(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeSetDacFormatReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeSetDacFormatReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCoreRegs::new(&mut pio);
    let code = set_dac_format_impl(st, &mut regs, &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeSetDacFormatReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x0019`: read the DAC width state. The
/// request block is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_dac_format(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeGetDacFormatReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeGetDacFormatReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let regs = LegacyCoreRegs::new(&mut pio);
    let code = get_dac_format_impl(st, &regs, &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeGetDacFormatReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x001A`: load palette registers from the
/// inline payload that follows the header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_set_palette_data(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeSetPaletteDataReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeSetPaletteDataReq) };
    let st = state();
    // Validate before bounding the packet: afterwards
    // payload_bytes is known to be consistent and capped (a count
    // of at most 256 entries), so the total below cannot wrap.
    if let Err(code) = palette_data_validate(st, &req) {
        return code;
    }
    let total = VbeSetPaletteDataReq::SIZE as u32 + req.payload_bytes;
    if !is_valid_caller_buf(req_lin, total, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let payload = unsafe {
        core::slice::from_raw_parts(
            (req_lin + VbeSetPaletteDataReq::SIZE as u32) as *const u8,
            req.payload_bytes as usize,
        )
    };
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCoreRegs::new(&mut pio);
    set_palette_data_write(&mut regs, &req, payload)
}

/// V86/PM32 API `AX=0x001B`: read palette registers back.
/// Allocated in v1.3, not implemented: UNSUPPORTED in every state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_palette_data(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeGetPaletteDataReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let _req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeGetPaletteDataReq) };
    get_palette_data_impl(state())
}

/// V86/PM32 API `AX=0x001C`: display window control — the spec's
/// deliberate failure in an LFB mode.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_window_control(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeWindowReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let _req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeWindowReq) };
    window_control_impl(state())
}

/// V86/PM32 API `AX=0x001D`: report the SetLfb-registered mode.
/// The request block is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_current_mode(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeGetCurrentModeReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeGetCurrentModeReq) };
    let code = get_current_mode_impl(state(), &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeGetCurrentModeReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x001E`: set the VBE/PM power state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_set_power_state(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeSetPowerStateReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeSetPowerStateReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let mut regs = LegacyCoreRegs::new(&mut pio);
    set_power_state_impl(st, &mut regs, POWER_ROUTE_PROVEN, &req)
}

/// V86/PM32 API `AX=0x001F`: report the power-state mask and
/// current state. The request block is written back on every outcome.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_get_power_state(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeGetPowerStateReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let mut req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeGetPowerStateReq) };
    let st = state();
    let mut pio = LiveVgaPio;
    let regs = LegacyCoreRegs::new(&mut pio);
    let code = get_power_state_impl(st, &regs, POWER_ROUTE_PROVEN, &mut req);
    unsafe {
        core::ptr::write_unaligned(req_lin as *mut VbeGetPowerStateReq, req);
    }
    code
}

/// V86/PM32 API `AX=0x0005`: wait for hardware 2D engine idle (no-op on SW path).
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_sync() -> u32 {
    let st = state();
    if st.hw_fault {
        return VBE_ERR_HW_TIMEOUT;
    }
    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        return match st.trident.sync(&mut bus) {
            Ok(()) => VBE_OK,
            Err(code) => {
                st.hw_fault = true;
                code
            }
        };
    }
    VBE_OK
}

/// V86/PM32 API `AX=0x0006`: sync hardware 2D GE and disable Trident MMIO bit 0
/// so subsequent VGA PIO / BIOS `INT 10h` mode switches succeed cleanly.
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_release_hw() -> u32 {
    let st = state();
    if st.mmio_lin != 0 {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        let mut pio = LiveVgaPio;
        return match st.trident.release_hw(&mut bus, &mut pio) {
            Ok(()) => {
                st.hw_fault = false;
                match st.clear_lfb_mapping() {
                    // The mode is torn down, so its surfaces die
                    // with it — and the cursor session dies with
                    // them, registers restored before the arena
                    // invalidation below. A failed release above
                    // leaves the mode, its surfaces and the session
                    // all in force.
                    Ok(()) => {
                        teardown_cursor(st);
                        st.arena.invalidate();
                        VBE_OK
                    }
                    Err(code) => code,
                }
            }
            Err(code) => {
                st.hw_fault = true;
                code
            }
        };
    }
    match st.clear_lfb_mapping() {
        Ok(()) => {
            teardown_cursor(st);
            st.arena.invalidate();
            VBE_OK
        }
        Err(code) => code,
    }
}

/// Called from `DllMain` (`DLL_PROCESS_DETACH`): hand the hardware
/// back and free every Jemm reservation this module holds.
///
/// Detach is the module's last chance to do this — after unload
/// nothing can call ReleaseHw or unmap — so the release is best
/// effort: a GE timeout must not strand the mappings, because the
/// alternative is leaking them until reboot, which is strictly
/// worse than freeing them with the engine possibly still busy
/// (its reset-on-timeout has already run at that point).
#[unsafe(no_mangle)]
pub extern "C" fn vbe_jlm_detach() {
    let st = state();
    // Restore the cursor registers while the module still can: after
    // unload nothing will, and a cursor left programmed would keep
    // displaying an image from a mapping that is about to go away.
    teardown_cursor(st);
    if st.mmio_lin != 0 {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        let mut pio = LiveVgaPio;
        let _ = st.trident.release_hw(&mut bus, &mut pio);
    }
    let _ = st.clear_lfb_mapping();
    if st.mmio_lin != 0 {
        let lin = st.mmio_lin;
        st.mmio_lin = 0;
        let _ = unsafe { vbe_unmap_mmio(lin) };
    }
    st.reset();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The JLM keeps one global state, so tests that touch it must
    /// not run concurrently: parallel tests would observe each
    /// other's half-configured state and flake. Every state-touching
    /// test below takes this lock for its whole run.
    static STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn caller_pointer_validation_v86_and_pm32() {
        // Null / IVT / BDA rejected for both V86 and PM32.
        assert!(!is_valid_caller_buf(0x0000, 16, false));
        assert!(!is_valid_caller_buf(0x04FF, 16, false));
        assert!(!is_valid_caller_buf(0x04FF, 16, true));
        // Conventional memory valid for V86.
        assert!(is_valid_caller_buf(0x1000, 40, false));
        // Above 640 KiB rejected for both transports until PM validation exists.
        assert!(!is_valid_caller_buf(0x000A_0000, 40, false));
        assert!(!is_valid_caller_buf(0x0010_0000, 40, true));
        assert!(is_valid_caller_buf(0x1000, 40, true));
        assert!(!is_valid_caller_buf(0x0009_FFF0, 40, true));
        // 32-bit wraparound rejected for PM32.
        assert!(!is_valid_caller_buf(0xFFFF_FFF0, 32, true));
    }

    #[test]
    fn init_and_caps_work_without_trident_hardware() {
        let _guard = STATE_LOCK.lock().unwrap();
        assert_eq!(vbe_jlm_init(), 1);
        let caps = build_caps(state());
        assert_eq!(caps.abi_version, FERRIC_VBE_ABI_VERSION);
        assert_eq!(caps.accel_backend, VBE_ACCEL_SW);
        assert_ne!(caps.caps_flags & VBE_CAP_SW_2D, 0);
        assert_ne!(caps.caps_flags & VBE_CAP_FILL_RECT, 0);
        assert_ne!(caps.caps_flags & VBE_CAP_BIT_BLT, 0);
        assert_ne!(caps.caps_flags & VBE_CAP_RGB555_SW, 0);
        assert_ne!(caps.caps_flags & VBE_CAP_UPLOAD, 0);
        assert_eq!(vbe_jlm_sync(), VBE_OK);
        assert_eq!(vbe_jlm_release_hw(), VBE_OK);
    }

    #[test]
    fn caps_hide_hardware_backend_after_latched_fault() {
        let _guard = STATE_LOCK.lock().unwrap();
        assert_eq!(vbe_jlm_init(), 1);
        let st = state();
        // Simulate a configured, healthy Trident.
        st.mmio_lin = 0x2000_0000;
        st.trident.hw_ready = true;
        let healthy = build_caps(st);
        assert_eq!(healthy.accel_backend, VBE_ACCEL_TRIDENT_8820);
        assert_ne!(healthy.caps_flags & VBE_CAP_HW_TRIDENT_2D, 0);
        // A latched fault blocks every op with HW_TIMEOUT, so caps
        // must stop advertising the hardware backend even though the
        // engine state still says ready.
        st.hw_fault = true;
        let faulted = build_caps(st);
        assert_eq!(faulted.accel_backend, VBE_ACCEL_SW);
        assert_eq!(faulted.caps_flags & VBE_CAP_HW_TRIDENT_2D, 0);
        assert_eq!(vbe_jlm_init(), 1);
    }

    #[test]
    fn detach_unmaps_lfb_and_mmio_reservations() {
        let _guard = STATE_LOCK.lock().unwrap();
        assert_eq!(vbe_jlm_init(), 1);
        let st = state();
        st.mmio_lin = 0x2000_0000;
        st.lfb_mapped = true;
        st.lfb_lin = 0x3000_0000;
        st.lfb_mapped_phys = 0xFC00_0000;
        st.lfb_mapped_size = 0x0010_0000;
        let before = UNMAP_CALLS.load(core::sync::atomic::Ordering::SeqCst);
        vbe_jlm_detach();
        // Exactly two reservations existed — the LFB mapping and the
        // BAR1 MMIO mapping — and detach must free both.
        assert_eq!(
            UNMAP_CALLS.load(core::sync::atomic::Ordering::SeqCst),
            before + 2
        );
        let st = state();
        assert_eq!(st.mmio_lin, 0);
        assert!(!st.lfb_mapped);
        assert_eq!(st.mode.width, 0);
    }

    const STALE: u32 = abi::vbe_abi::VBE_ERR_STALE_HANDLE;
    const NO_SPACE: u32 = abi::vbe_abi::VBE_ERR_NO_SURFACE_SPACE;

    fn surface_mode() -> VbeModeDesc {
        VbeModeDesc {
            width: 64,
            height: 48,
            pitch: 256,
            bpp: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
            lfb_phys: 0xFC00_0000,
            lfb_size: 256 * 48,
            mode_num: 0x4112,
            reserved: 0,
        }
    }

    /// A software-only state with the test mode committed over a
    /// fictitious 64 KiB mapping. `lfb_lin` deliberately points
    /// nowhere: the surface state-machine tests only exercise paths
    /// that resolve handles and validate geometry before any
    /// framebuffer byte is touched. Pixel movement itself is
    /// covered by the arena tests and the QEMU smoke.
    fn surface_state() -> VbeState {
        let mut st = VbeState::new();
        st.mode = surface_mode();
        st.lfb_mapped = true;
        st.lfb_lin = 0x3000_0000;
        st.lfb_mapped_phys = 0xFC00_0000;
        st.lfb_mapped_size = 0x1_0000;
        st
    }

    fn configure_req() -> VbeConfigureArenaReq {
        // Scanout is 256*48 = 12288 bytes (already page-rounded);
        // the arena takes the rest of the 64 KiB mapping.
        VbeConfigureArenaReq {
            offscreen_offset: 256 * 48,
            offscreen_size: 0x1_0000 - 256 * 48,
            image_pages: 1,
            reserved: 0,
        }
    }

    fn configured_surface_state() -> VbeState {
        let mut st = surface_state();
        assert_eq!(configure_arena_impl(&mut st, &configure_req()), VBE_OK);
        st
    }

    fn create_req(width: u16, height: u16) -> VbeCreateSurfaceReq {
        VbeCreateSurfaceReq { width, height, flags: 0, handle: 0 }
    }

    fn poke_global_surface_mode() {
        let st = state();
        st.mode = surface_mode();
        st.lfb_mapped = true;
        st.lfb_lin = 0x3000_0000;
        st.lfb_mapped_phys = 0xFC00_0000;
        st.lfb_mapped_size = 0x1_0000;
    }

    #[test]
    fn surface_ops_follow_configuration_state() {
        let mut st = VbeState::new();
        let mut req = create_req(16, 16);
        // No mode committed yet.
        assert_eq!(create_surface_impl(&mut st, &mut req), VBE_ERR_NOT_CONFIGURED);
        assert_eq!(req.handle, 0);

        let mut st = surface_state();
        // Mode committed but the arena is not configured: the ops
        // refuse and caps do not advertise the bit.
        assert_eq!(create_surface_impl(&mut st, &mut req), VBE_ERR_NOT_CONFIGURED);
        assert_eq!(build_caps(&st).caps_flags & VBE_CAP_SURFACES, 0);

        // Inconsistent firmware fields fail closed and change nothing.
        let bad = [
            VbeConfigureArenaReq { reserved: 1, ..configure_req() },
            VbeConfigureArenaReq { image_pages: 0, ..configure_req() },
            VbeConfigureArenaReq { offscreen_offset: 0, ..configure_req() },
            VbeConfigureArenaReq { offscreen_size: 0, ..configure_req() },
            VbeConfigureArenaReq { offscreen_size: 0x1_0000, ..configure_req() },
        ];
        for req_bad in bad {
            assert_ne!(configure_arena_impl(&mut st, &req_bad), VBE_OK);
            assert!(!st.arena.is_configured());
        }

        assert_eq!(configure_arena_impl(&mut st, &configure_req()), VBE_OK);
        assert_ne!(build_caps(&st).caps_flags & VBE_CAP_SURFACES, 0);
    }

    #[test]
    fn configure_arena_reserves_through_the_last_flip_page() {
        let mut st = surface_state();
        // Two image pages reserve 24576 bytes; an offset covering
        // only the first page contradicts that reservation, because
        // a flip can display either page.
        let one_page = VbeConfigureArenaReq { image_pages: 2, ..configure_req() };
        assert_eq!(configure_arena_impl(&mut st, &one_page), VBE_ERR_INVALID_MODE);
        assert!(!st.arena.is_configured());
        let two_pages = VbeConfigureArenaReq {
            offscreen_offset: 2 * 256 * 48,
            offscreen_size: 0x1_0000 - 2 * 256 * 48,
            ..configure_req()
        };
        assert_eq!(configure_arena_impl(&mut st, &two_pages), VBE_OK);
        assert!(st.arena.is_configured());
    }

    #[test]
    fn create_destroy_and_stale_handle_semantics() {
        let mut st = configured_surface_state();
        let mut req = create_req(16, 16);
        assert_eq!(create_surface_impl(&mut st, &mut req), VBE_OK);
        let handle = req.handle;
        assert_ne!(handle, 0);

        // Bad requests fail without consuming a slot or a handle.
        let mut flagged = VbeCreateSurfaceReq { flags: 1, ..create_req(16, 16) };
        assert_eq!(create_surface_impl(&mut st, &mut flagged), VBE_ERR_INVALID_RECT);
        assert_eq!(flagged.handle, 0);
        let mut too_wide = create_req(65, 16);
        assert_eq!(create_surface_impl(&mut st, &mut too_wide), VBE_ERR_INVALID_RECT);
        let mut empty = create_req(16, 0);
        assert_eq!(create_surface_impl(&mut st, &mut empty), VBE_ERR_INVALID_RECT);

        // Blit geometry is validated against the live surface and
        // the visible mode before anything moves.
        let bad_blit = VbeBlitSurfaceReq {
            handle, src_x: 0, src_y: 0, dst_x: 60, dst_y: 0, w: 16, h: 16, rop: 0xCC,
        };
        assert_eq!(blit_surface_impl(&mut st, &bad_blit), VBE_ERR_INVALID_RECT);
        // So is upload geometry, against the surface's own bounds.
        let bad_upload = VbeUploadSurfaceReq {
            handle, x: 8, y: 0, w: 16, h: 16, payload_bytes: 16 * 16 * 4, reserved: 0,
        };
        assert_eq!(upload_surface_validate(&st, &bad_upload), Err(VBE_ERR_INVALID_RECT));

        let destroy = VbeDestroySurfaceReq { handle };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);
        // A double-destroy is a stale handle, not a special case,
        // and every other surface op agrees about the dead handle.
        assert_eq!(destroy_surface_impl(&mut st, &destroy), STALE);
        let blit = VbeBlitSurfaceReq {
            handle, src_x: 0, src_y: 0, dst_x: 0, dst_y: 0, w: 16, h: 16, rop: 0xCC,
        };
        assert_eq!(blit_surface_impl(&mut st, &blit), STALE);
        let upload = VbeUploadSurfaceReq {
            handle, x: 0, y: 0, w: 16, h: 16, payload_bytes: 16 * 16 * 4, reserved: 0,
        };
        assert_eq!(upload_surface_validate(&st, &upload), Err(STALE));
    }

    #[test]
    fn seventeenth_surface_reports_no_surface_space() {
        let mut st = configured_surface_state();
        let mut handles = Vec::new();
        for _ in 0..16 {
            let mut req = create_req(16, 4);
            assert_eq!(create_surface_impl(&mut st, &mut req), VBE_OK);
            handles.push(req.handle);
        }
        let mut extra = create_req(16, 4);
        assert_eq!(create_surface_impl(&mut st, &mut extra), NO_SPACE);
        assert_eq!(extra.handle, 0);
        // Freeing one makes room again, under a fresh serial.
        let destroy = VbeDestroySurfaceReq { handle: handles[0] };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);
        let mut again = create_req(16, 4);
        assert_eq!(create_surface_impl(&mut st, &mut again), VBE_OK);
        assert_ne!(again.handle, handles[0]);
    }

    #[test]
    fn release_retires_handles_but_failed_reconfigure_preserves_them() {
        let _guard = STATE_LOCK.lock().unwrap();
        assert_eq!(vbe_jlm_init(), 1);
        poke_global_surface_mode();
        assert_eq!(configure_arena_impl(state(), &configure_req()), VBE_OK);
        let mut req = create_req(16, 16);
        assert_eq!(create_surface_impl(state(), &mut req), VBE_OK);
        let handle = req.handle;

        // A failed reconfigure preserves the live surface...
        let bad = VbeConfigureArenaReq { offscreen_offset: 0, ..configure_req() };
        assert_ne!(configure_arena_impl(state(), &bad), VBE_OK);
        assert!(state().arena.get(SurfaceHandle::from_abi(handle)).is_ok());

        // ...but ReleaseHw tears the mode down and retires it: once
        // a new mode and arena are in place, the old handle is stale.
        assert_eq!(vbe_jlm_release_hw(), VBE_OK);
        poke_global_surface_mode();
        assert_eq!(configure_arena_impl(state(), &configure_req()), VBE_OK);
        let destroy = VbeDestroySurfaceReq { handle };
        assert_eq!(destroy_surface_impl(state(), &destroy), STALE);
        assert_eq!(vbe_jlm_init(), 1);
    }

    #[test]
    fn handles_never_alias_across_detach() {
        let _guard = STATE_LOCK.lock().unwrap();
        assert_eq!(vbe_jlm_init(), 1);
        poke_global_surface_mode();
        assert_eq!(configure_arena_impl(state(), &configure_req()), VBE_OK);
        let mut first = create_req(16, 16);
        assert_eq!(create_surface_impl(state(), &mut first), VBE_OK);

        vbe_jlm_detach();
        assert_eq!(vbe_jlm_init(), 1);
        poke_global_surface_mode();
        assert_eq!(configure_arena_impl(state(), &configure_req()), VBE_OK);
        let mut second = create_req(16, 16);
        assert_eq!(create_surface_impl(state(), &mut second), VBE_OK);

        // Same slot, but the arena serial survived detach, so the
        // handles differ and the pre-detach one is stale.
        assert_ne!(first.handle, second.handle);
        let destroy = VbeDestroySurfaceReq { handle: first.handle };
        assert_eq!(destroy_surface_impl(state(), &destroy), STALE);
        assert_eq!(vbe_jlm_init(), 1);
    }

    #[test]
    fn stale_handle_fuzz_never_touches_live_surfaces() {
        let mut st = configured_surface_state();
        let mut live = Vec::new();
        for _ in 0..3 {
            let mut req = create_req(16, 16);
            assert_eq!(create_surface_impl(&mut st, &mut req), VBE_OK);
            live.push(req.handle);
        }
        // xorshift64: deterministic, no external crates.
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        for i in 0..4096 {
            // Mix raw random handles with near-misses of live ones.
            // A single-bit flip can change the slot or the serial,
            // but a slot only ever holds one live serial, so every
            // mutation is stale too.
            let forged = if i % 2 == 0 {
                next()
            } else {
                live[(next() % 3) as usize] ^ (1u64 << (next() % 40))
            };
            let destroy = VbeDestroySurfaceReq { handle: forged };
            assert_eq!(destroy_surface_impl(&mut st, &destroy), STALE);
            let blit = VbeBlitSurfaceReq {
                handle: forged, src_x: 0, src_y: 0, dst_x: 0, dst_y: 0,
                w: 16, h: 16, rop: 0xCC,
            };
            assert_eq!(blit_surface_impl(&mut st, &blit), STALE);
            let upload = VbeUploadSurfaceReq {
                handle: forged, x: 0, y: 0, w: 4, h: 4,
                payload_bytes: 64, reserved: 0,
            };
            assert_eq!(upload_surface_validate(&st, &upload), Err(STALE));
        }
        // The live surfaces survived the whole stream untouched.
        for handle in live {
            let destroy = VbeDestroySurfaceReq { handle };
            assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);
        }
    }

    use crate::trident_cursor::test_support::SiliconPio;

    fn trident_info() -> TridentPciInfo {
        TridentPciInfo {
            bus: 1,
            dev: 0,
            func: 0,
            vendor: 0x1023,
            device: 0x8820,
            rev: 0x82,
            lfb_bar0_phys: 0xFC00_0000,
            mmio_bar1_phys: 0xFBC0_0000,
        }
    }

    /// A configured surface state that also probed a Trident, so the
    /// whole cursor chain (probe + mode + configured arena +
    /// reservation) is in place. Scanout is one page of
    /// 256*48 = 12288 bytes, so the reserved region is the flip
    /// pool's tail, [12288 - 1024, 12288), just below the arena.
    fn cursor_state() -> VbeState {
        let mut st = configured_surface_state();
        st.pci = Some(trident_info());
        st
    }

    fn acquire_req() -> VbeCursorAcquireReq {
        VbeCursorAcquireReq { fg: 0x0011_2233, bg: 0x0044_5566, reserved: 0 }
    }

    /// Seed the model register file the way firmware that left a
    /// hidden cursor behind would: a pattern across 0x40..=0x50 with
    /// the control register hidden (enable bit clear, so acquisition
    /// may proceed). Returns the seeded range for restore checks.
    fn seed_hidden_cursor(pio: &mut SiliconPio) -> [u8; 17] {
        let mut seed = [0u8; 17];
        for (i, v) in seed.iter_mut().enumerate() {
            *v = 0xA0 + i as u8;
            pio.regs[0x40 + i] = *v;
        }
        pio.regs[0x50] = 0x41;
        seed[16] = 0x41;
        seed
    }

    #[test]
    fn cursor_cap_gating_follows_probe_mode_and_reservation() {
        let mut pio = SiliconPio::new();
        seed_hidden_cursor(&mut pio);
        let mut fb = vec![0u8; 0x1_0000];
        let image = [0x42u8; 1024];

        // No Trident probed: bit clear, and acquire is unsupported
        // even though mode and arena are fully configured.
        let mut st = configured_surface_state();
        assert_eq!(build_caps(&st).caps_flags & VBE_CAP_HW_CURSOR, 0);
        let mut regs = LegacyCursorRegs(&mut pio);
        assert_eq!(
            cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image),
            VBE_ERR_UNSUPPORTED
        );

        // Trident but no mode committed: bit clear, not configured.
        let mut st = VbeState::new();
        st.pci = Some(trident_info());
        assert_eq!(build_caps(&st).caps_flags & VBE_CAP_HW_CURSOR, 0);
        let mut regs = LegacyCursorRegs(&mut pio);
        assert_eq!(
            cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image),
            VBE_ERR_NOT_CONFIGURED
        );

        // Trident + mode, but the arena was never configured.
        let mut st = surface_state();
        st.pci = Some(trident_info());
        assert_eq!(build_caps(&st).caps_flags & VBE_CAP_HW_CURSOR, 0);

        // The full chain: the bit is advertised.
        let st = cursor_state();
        assert_ne!(build_caps(&st).caps_flags & VBE_CAP_HW_CURSOR, 0);

        // An arena configured entirely above the cursor limit —
        // the top-anchored shape the silicon ladder exercised —
        // still lights the bit: the reservation no longer comes
        // from the arena, it is held at the flip-page pool's tail
        // below scanout, so where the client put the arena cannot
        // starve it. (An arena-sourced reservation left the bit
        // clear in exactly this configuration on silicon;
        // VCURQ2.LOG is the evidence, PLAN.md Phase 3.)
        let mut st = surface_state();
        st.pci = Some(trident_info());
        st.lfb_mapped_size = 0x80_0000;
        let high = VbeConfigureArenaReq {
            offscreen_offset: 0x50_0000,
            offscreen_size: 0x10_0000,
            image_pages: 1,
            reserved: 0,
        };
        assert_eq!(configure_arena_impl(&mut st, &high), VBE_OK);
        assert!(st.arena.is_configured());
        let region = st.arena.reserved_region().unwrap();
        assert_eq!(region.offset + region.length, 256 * 48);
        assert_ne!(build_caps(&st).caps_flags & VBE_CAP_HW_CURSOR, 0);
        let mut regs = LegacyCursorRegs(&mut pio);
        assert_eq!(
            cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image),
            VBE_OK
        );
        assert_eq!(cursor_release_impl(&mut st, &mut regs), VBE_OK);
    }

    #[test]
    fn cursor_lifecycle_against_the_silicon_model() {
        let mut st = cursor_state();
        let mut pio = SiliconPio::new();
        let seed = seed_hidden_cursor(&mut pio);
        let mut regs = LegacyCursorRegs(&mut pio);
        let mut fb = vec![0u8; 0x1_0000];
        let image = [0x42u8; 1024];

        assert_eq!(cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image), VBE_OK);
        let session = st.cursor.as_ref().unwrap();
        assert!(!session.is_visible());
        let offset = session.image_offset() as usize;
        assert_eq!(offset, 256 * 48 - 1024);
        // The image landed in the reserved region, and the acquire
        // colours are in the model's stored slots.
        assert!(fb[offset..offset + 1024].iter().all(|v| *v == 0x42));
        assert_eq!(regs.read(0x48), 0x33);
        assert_eq!(regs.read(0x49), 0x22);
        assert_eq!(regs.read(0x4A), 0x11);
        assert_eq!(regs.read(0x4C), 0x66);
        assert_eq!(regs.read(0x4D), 0x55);
        assert_eq!(regs.read(0x4E), 0x44);

        // Move shows the cursor; a partially negative position uses
        // the hardware offset registers instead of wrapping.
        let mv = VbeCursorMoveReq { x: -3, y: 20, reserved: 0 };
        assert_eq!(cursor_move_impl(&mut st, &mut regs, &mv), VBE_OK);
        assert!(st.cursor.as_ref().unwrap().is_visible());
        assert_eq!(regs.read(0x46), 3);
        assert_eq!(regs.read(0x40), 0);
        assert_eq!(regs.read(0x42), 20);
        assert_eq!(regs.read(0x50), 0xC1);

        // Hide keeps the session; show re-asserts the last position.
        assert_eq!(cursor_hide_impl(&mut st, &mut regs), VBE_OK);
        assert_eq!(regs.read(0x50), 0x41);
        assert_eq!(cursor_show_impl(&mut st, &mut regs), VBE_OK);
        assert_eq!(regs.read(0x50), 0xC1);
        assert_eq!(regs.read(0x46), 3);

        // SetColors through the dispatch impl; SetImage replaces the
        // backing bytes and hides the cursor again.
        let colors = VbeCursorColorsReq { fg: 0x00AA_BBCC, bg: 0x0012_3456, reserved: 0 };
        assert_eq!(cursor_set_colors_impl(&mut st, &mut regs, &colors), VBE_OK);
        assert_eq!(regs.read(0x48), 0xCC);
        assert_eq!(regs.read(0x4E), 0x12);
        let set_image = VbeCursorSetImageReq { reserved: 0 };
        let image2 = [0x99u8; 1024];
        assert_eq!(cursor_set_image_impl(&mut st, &mut regs, &mut fb, &set_image, &image2), VBE_OK);
        assert!(fb[offset..offset + 1024].iter().all(|v| *v == 0x99));
        assert!(!st.cursor.as_ref().unwrap().is_visible());

        // Release restores the seeded range byte-identical, and the
        // session is gone for every later op.
        assert_eq!(cursor_release_impl(&mut st, &mut regs), VBE_OK);
        assert!(st.cursor.is_none());
        for (i, &want) in seed.iter().enumerate() {
            let idx = 0x40 + i as u8;
            // 0x4B/0x4F store nothing on this silicon (the Phase 3
            // verdict): there is no fourth colour byte to save or
            // restore, so they read back zero whatever the seed held.
            let want = if idx == 0x4B || idx == 0x4F { 0 } else { want };
            assert_eq!(regs.read(idx), want);
        }
        assert_eq!(cursor_release_impl(&mut st, &mut regs), VBE_ERR_NOT_CONFIGURED);
        assert_eq!(cursor_move_impl(&mut st, &mut regs, &mv), VBE_ERR_NOT_CONFIGURED);
        assert_eq!(cursor_hide_impl(&mut st, &mut regs), VBE_ERR_NOT_CONFIGURED);
        // The whole lifecycle never once read the index port.
        assert_eq!(regs.0.index_reads.get(), 0);
    }

    #[test]
    fn cursor_busy_on_double_acquire_and_visible_firmware_cursor() {
        let mut fb = vec![0u8; 0x1_0000];
        let image = [0x42u8; 1024];

        let mut st = cursor_state();
        let mut pio = SiliconPio::new();
        seed_hidden_cursor(&mut pio);
        let mut regs = LegacyCursorRegs(&mut pio);
        assert_eq!(cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image), VBE_OK);
        // A second acquire while the session is held is BUSY...
        assert_eq!(cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image), VBE_ERR_BUSY);
        assert_eq!(cursor_release_impl(&mut st, &mut regs), VBE_OK);

        // ...and a visible firmware cursor is refused by the session
        // before any register write.
        let mut st = cursor_state();
        let mut pio = SiliconPio::new();
        pio.regs[0x50] = 0xC1;
        let mut regs = LegacyCursorRegs(&mut pio);
        assert_eq!(cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &image), VBE_ERR_BUSY);
        assert!(regs.0.data_writes().is_empty());
        assert!(st.cursor.is_none());
    }

    #[test]
    fn cursor_reservation_survives_surface_starvation() {
        let mut st = cursor_state();
        // Fill every client slot, so the table is the binding limit.
        let mut handles = Vec::new();
        for _ in 0..16 {
            let mut req = create_req(16, 4);
            assert_eq!(create_surface_impl(&mut st, &mut req), VBE_OK);
            handles.push(req.handle);
        }
        let mut extra = create_req(16, 4);
        assert_eq!(create_surface_impl(&mut st, &mut extra), NO_SPACE);
        // Fragment the space that remains: free one surface and take
        // a smaller one in its hole, leaving a sliver behind.
        let destroy = VbeDestroySurfaceReq { handle: handles[5] };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);
        let mut small = create_req(16, 2);
        assert_eq!(create_surface_impl(&mut st, &mut small), VBE_OK);

        // Acquisition still succeeds: its backing was reserved at
        // ConfigureArena time, ahead of all of this churn, and no
        // live surface was displaced to make room for it.
        let mut pio = SiliconPio::new();
        seed_hidden_cursor(&mut pio);
        let mut regs = LegacyCursorRegs(&mut pio);
        let mut fb = vec![0u8; 0x1_0000];
        assert_eq!(cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &[0x42; 1024]), VBE_OK);
        assert_eq!(st.cursor.as_ref().unwrap().image_offset(), 256 * 48 - 1024);
        let destroy = VbeDestroySurfaceReq { handle: small.handle };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);
        let destroy = VbeDestroySurfaceReq { handle: handles[0] };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);
    }

    #[test]
    fn cursor_teardown_precedes_arena_region_reuse() {
        let mut st = cursor_state();
        let mut pio = SiliconPio::new();
        let seed = seed_hidden_cursor(&mut pio);
        let mut regs = LegacyCursorRegs(&mut pio);
        let mut fb = vec![0u8; 0x1_0000];
        assert_eq!(cursor_acquire_impl(&mut st, &mut regs, &mut fb, &acquire_req(), &[0x42; 1024]), VBE_OK);
        let reserved_offset = st.arena.reserved_region().unwrap().offset;

        // The mode-retirement sequence every provider path uses:
        // session teardown first, arena invalidation after.
        teardown_cursor_with(&mut st, &mut regs);
        assert!(st.cursor.is_none());
        // The registers are already restored at this point, with the
        // control register written last...
        for (i, &want) in seed.iter().enumerate() {
            let idx = 0x40 + i as u8;
            // 0x4B/0x4F store nothing on this silicon (the Phase 3
            // verdict): there is no fourth colour byte to save or
            // restore, so they read back zero whatever the seed held.
            let want = if idx == 0x4B || idx == 0x4F { 0 } else { want };
            assert_eq!(regs.read(idx), want);
        }
        let writes = regs.0.data_writes();
        assert_eq!(writes.last(), Some(&(0x50, seed[16])));
        // ...while the region is still reserved, so nothing could
        // have reused it in between.
        assert_eq!(st.arena.reserved_region().unwrap().offset, reserved_offset);

        // Only arena teardown releases the claim on the region.
        // The region itself was flip-pool space, never arena
        // space, so after a raw reconfigure with no reservation
        // step the first client surface lands at the arena start
        // (the scanout end) — not at the cursor's old offset,
        // which no client surface can ever be handed.
        st.arena.invalidate();
        assert_eq!(st.arena.reserved_region(), None);
        st.arena
            .configure(256 * 48, 256 * 48, 0x1_0000 - 256 * 48, 0x1_0000)
            .unwrap();
        let mut req = create_req(16, 16);
        assert_eq!(create_surface_impl(&mut st, &mut req), VBE_OK);
        let surface = st.arena.get(SurfaceHandle::from_abi(req.handle)).unwrap();
        assert_eq!(surface.offset, 256 * 48);
        assert_ne!(surface.offset, reserved_offset);
    }

    #[test]
    fn release_hw_path_drops_the_cursor_session() {
        let _guard = STATE_LOCK.lock().unwrap();
        assert_eq!(vbe_jlm_init(), 1);
        poke_global_surface_mode();
        state().pci = Some(trident_info());
        assert_eq!(configure_arena_impl(state(), &configure_req()), VBE_OK);
        assert_ne!(build_caps(state()).caps_flags & VBE_CAP_HW_CURSOR, 0);
        let mut fb = vec![0u8; 0x1_0000];
        let mut pio = SiliconPio::new();
        seed_hidden_cursor(&mut pio);
        let mut regs = LegacyCursorRegs(&mut pio);
        assert_eq!(
            cursor_acquire_impl(state(), &mut regs, &mut fb, &acquire_req(), &[0x42; 1024]),
            VBE_OK
        );
        assert!(state().cursor.is_some());
        // The extern ReleaseHw path tears the session down with the
        // mode. (On host the live port writes are no-ops; the
        // register-level restore order is proven against the model
        // in cursor_teardown_precedes_arena_region_reuse.)
        assert_eq!(vbe_jlm_release_hw(), VBE_OK);
        assert!(state().cursor.is_none());
        assert_eq!(vbe_jlm_init(), 1);
    }

    use crate::core_regs::test_support::CoreModelPio;

    /// A Trident-probed mode state for the Phase 4 families: the
    /// surface fixture's 64x48 mode with the aperture widened to
    /// the full 64 KiB mapping, so display-start and scanline
    /// geometry have room to move.
    fn core_mode_state() -> VbeState {
        let mut st = surface_state();
        st.mode.lfb_size = 0x1_0000;
        st.pci = Some(trident_info());
        st
    }

    #[test]
    fn display_start_validation_and_tracked_get() {
        let mut pio = CoreModelPio::new();
        let set = |offset: u32, flags: u32| VbeSetDisplayStartReq { offset, flags, reserved: 0 };

        // No mode committed.
        let mut st = VbeState::new();
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(0, 0)),
                VBE_ERR_NOT_CONFIGURED
            );
        }
        // Mode but no Trident probed: the registers are Trident
        // registers, so the op refuses like CursorAcquire does.
        let mut st = surface_state();
        st.mode.lfb_size = 0x1_0000;
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(0, 0)),
                VBE_ERR_UNSUPPORTED
            );
        }

        let mut st = core_mode_state();
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            // Reserved field, the reserved SCHEDULED flag, and an
            // undefined flag bit are all flags violations.
            let mut bad = set(0, 0);
            bad.reserved = 1;
            assert_eq!(set_display_start_impl(&mut st, &mut regs, &bad), VBE_ERR_INVALID_RECT);
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(0, VBE_DS_SCHEDULED)),
                VBE_ERR_INVALID_RECT
            );
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(0, 0x40)),
                VBE_ERR_INVALID_RECT
            );
            // Misaligned to the 4-byte start granularity.
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(2, 0)),
                VBE_ERR_INVALID_RECT
            );
            // Aligned but the full page no longer fits the mapping.
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(0x1_0000, 0)),
                VBE_ERR_INVALID_RECT
            );
            // Past the 20-bit register field (isolated by widening
            // the mapping so the page-fit check cannot fire first).
            st.lfb_mapped_size = 0x0100_0000;
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(0x0040_0000, 0)),
                VBE_ERR_INVALID_RECT
            );
            st.lfb_mapped_size = 0x1_0000;

            // Happy path: 12288 bytes = 3072 units = 0xC00.
            assert_eq!(set_display_start_impl(&mut st, &mut regs, &set(12288, 0)), VBE_OK);
        }
        assert_eq!(pio.crtc[0x0C], 0x0C);
        assert_eq!(pio.crtc[0x0D], 0x00);
        let mut get = VbeGetDisplayStartReq { offset: 0, pending_offset: 0, flip_pending: 0, reserved: 0 };
        assert_eq!(get_display_start_impl(&st, &mut get), VBE_OK);
        assert_eq!(get.offset, 12288);
        assert_eq!(get.pending_offset, 0);
        assert_eq!(get.flip_pending, 0);

        // WAIT with no retrace coming: timeout, nothing programmed,
        // tracked state untouched.
        let writes_before = pio.crtc_data_writes().len();
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(8192, VBE_DS_WAIT)),
                VBE_ERR_HW_TIMEOUT
            );
        }
        assert_eq!(pio.crtc_data_writes().len(), writes_before);
        assert_eq!(st.display_start, 12288);
        // WAIT with retrace arriving programs the new start.
        pio.retrace = true;
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(set_display_start_impl(&mut st, &mut regs, &set(8192, VBE_DS_WAIT)), VBE_OK);
        }
        assert_eq!(st.display_start, 8192);
    }

    /// A Trident-probed state with a three-page flip pool: the
    /// 64x48 fixture mode (frame 12288, already page-rounded) with
    /// image_pages = 3, so ConfigureArena places the cursor
    /// reservation at the pool tail, [35840, 36864), inside page 2
    /// ([24576, 36864)). The arena takes the rest of the 64 KiB
    /// mapping.
    fn reservation_state() -> VbeState {
        let mut st = surface_state();
        st.pci = Some(trident_info());
        let req = VbeConfigureArenaReq {
            offscreen_offset: 3 * 256 * 48,
            offscreen_size: 0x1_0000 - 3 * 256 * 48,
            image_pages: 3,
            reserved: 0,
        };
        assert_eq!(configure_arena_impl(&mut st, &req), VBE_OK);
        let region = st.arena.reserved_region().expect("reservation held");
        assert_eq!(region.offset, 35840);
        assert_eq!(region.length, 1024);
        st
    }

    #[test]
    fn display_start_refuses_starts_exposing_the_cursor_reservation_page() {
        let mut pio = CoreModelPio::new();
        let set = |offset: u32| VbeSetDisplayStartReq { offset, flags: 0, reserved: 0 };
        let mut st = reservation_state();
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            // Pages 0 and 1 never reach the reservation's page.
            assert_eq!(set_display_start_impl(&mut st, &mut regs, &set(0)), VBE_OK);
            assert_eq!(set_display_start_impl(&mut st, &mut regs, &set(12288)), VBE_OK);
            // Boundary: the visible frame ends four bytes before
            // page 2 begins — not exposure.
            assert_eq!(set_display_start_impl(&mut st, &mut regs, &set(12284)), VBE_OK);
            assert_eq!(st.display_start, 12284);
        }
        // A start whose frame straddles into page 2, and the
        // reservation's page itself: both refused, and the refusal
        // is pure validation — no register write, and the tracked
        // start keeps its last accepted value.
        let writes_before = pio.crtc_data_writes().len();
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(16384)),
                VBE_ERR_INVALID_RECT
            );
            assert_eq!(
                set_display_start_impl(&mut st, &mut regs, &set(24576)),
                VBE_ERR_INVALID_RECT
            );
        }
        assert_eq!(pio.crtc_data_writes().len(), writes_before);
        assert_eq!(st.display_start, 12284);
        let mut get = VbeGetDisplayStartReq { offset: 0, pending_offset: 0, flip_pending: 0, reserved: 0 };
        assert_eq!(get_display_start_impl(&st, &mut get), VBE_OK);
        assert_eq!(get.offset, 12284);

        // No reservation held (arena never configured): the same
        // offsets are ordinary starts — the rule changes nothing.
        let mut st = core_mode_state();
        assert!(st.arena.reserved_region().is_none());
        let mut regs = LegacyCoreRegs::new(&mut pio);
        assert_eq!(set_display_start_impl(&mut st, &mut regs, &set(24576)), VBE_OK);
        assert_eq!(st.display_start, 24576);
    }

    #[test]
    fn scanline_adoption_invalidates_surfaces_and_cursor() {
        let mut core_pio = CoreModelPio::new();
        let mut core_regs = LegacyCoreRegs::new(&mut core_pio);
        let mut cursor_pio = SiliconPio::new();
        let seed = seed_hidden_cursor(&mut cursor_pio);
        let mut fb = vec![0u8; 0x1_0000];

        let mut st = configured_surface_state();
        st.mode.lfb_size = 0x1_0000;
        st.pci = Some(trident_info());
        let mut create = create_req(16, 16);
        assert_eq!(create_surface_impl(&mut st, &mut create), VBE_OK);
        let handle = create.handle;
        let mut req = VbeSetScanlineReq { requested: 512, flags: VBE_SL_BYTES, actual_bytes: 0, actual_pixels: 0 };
        {
            let mut cursor_regs = LegacyCursorRegs(&mut cursor_pio);
            assert_eq!(
                cursor_acquire_impl(&mut st, &mut cursor_regs, &mut fb, &acquire_req(), &[0x42; 1024]),
                VBE_OK
            );
            assert!(st.cursor.is_some());
            // A display start in the old pitch, to prove adoption
            // resets it.
            let ds = VbeSetDisplayStartReq { offset: 12288, flags: 0, reserved: 0 };
            assert_eq!(set_display_start_impl(&mut st, &mut core_regs, &ds), VBE_OK);
            assert_eq!(set_scanline_impl(&mut st, &mut core_regs, &mut cursor_regs, &mut req), VBE_OK);
        }
        assert_eq!(req.actual_bytes, 512);
        assert_eq!(req.actual_pixels, 128);
        assert_eq!(st.mode.pitch, 512);
        // SetLfb-grade invalidation: arena unconfigured, the old
        // handle stale, the cursor session gone with its registers
        // restored (0x4B/0x4F store nothing on silicon and are
        // carved out of the comparison, as in the cursor tests).
        assert!(!st.arena.is_configured());
        let destroy = VbeDestroySurfaceReq { handle };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), abi::vbe_abi::VBE_ERR_STALE_HANDLE);
        assert!(st.cursor.is_none());
        for i in 0..17usize {
            if i == 0x0B || i == 0x0F {
                continue;
            }
            assert_eq!(cursor_pio.regs[0x40 + i], seed[i], "CRTC {:#04x} not restored", 0x40 + i);
        }
        let mut get_ds = VbeGetDisplayStartReq { offset: 0, pending_offset: 0, flip_pending: 0, reserved: 0 };
        assert_eq!(get_display_start_impl(&st, &mut get_ds), VBE_OK);
        assert_eq!(get_ds.offset, 0);

        let mut get = VbeGetScanlineReq {
            bytes_per_scanline: 0,
            pixels_per_scanline: 0,
            max_bytes: 0,
            max_pixels: 0,
            max_lines: 0,
        };
        assert_eq!(get_scanline_impl(&st, &mut get), VBE_OK);
        assert_eq!(get.bytes_per_scanline, 512);
        assert_eq!(get.pixels_per_scanline, 128);
        assert_eq!(get.max_bytes, 8184);
        assert_eq!(get.max_pixels, 2046);
        assert_eq!(get.max_lines, 128);

        // A failed set changes nothing: surfaces, pitch, session.
        let mut st = configured_surface_state();
        st.mode.lfb_size = 0x1_0000;
        st.pci = Some(trident_info());
        let mut create = create_req(16, 16);
        assert_eq!(create_surface_impl(&mut st, &mut create), VBE_OK);
        let mut req = VbeSetScanlineReq { requested: 8192, flags: VBE_SL_BYTES, actual_bytes: 0, actual_pixels: 0 };
        assert_eq!(
            set_scanline_impl(&mut st, &mut core_regs, &mut LegacyCursorRegs(&mut cursor_pio), &mut req),
            VBE_ERR_UNSUPPORTED
        );
        assert_eq!(req.actual_bytes, 0);
        assert_eq!(st.mode.pitch, 256);
        assert!(st.arena.is_configured());
        let destroy = VbeDestroySurfaceReq { handle: create.handle };
        assert_eq!(destroy_surface_impl(&mut st, &destroy), VBE_OK);

        // Rounding and the pixels form, on a plain mode state.
        let mut st = core_mode_state();
        let mut req = VbeSetScanlineReq { requested: 300, flags: VBE_SL_BYTES, actual_bytes: 0, actual_pixels: 0 };
        assert_eq!(set_scanline_impl(&mut st, &mut core_regs, &mut LegacyCursorRegs(&mut cursor_pio), &mut req), VBE_OK);
        assert_eq!(req.actual_bytes, 304);
        assert_eq!(req.actual_pixels, 76);
        let mut req = VbeSetScanlineReq { requested: 101, flags: 0, actual_bytes: 0, actual_pixels: 0 };
        assert_eq!(set_scanline_impl(&mut st, &mut core_regs, &mut LegacyCursorRegs(&mut cursor_pio), &mut req), VBE_OK);
        assert_eq!(req.actual_bytes, 408);
        assert_eq!(req.actual_pixels, 102);
        // Zero, past-maximum, and below-the-visible-line requests.
        let mut req = VbeSetScanlineReq { requested: 0, flags: VBE_SL_BYTES, actual_bytes: 0, actual_pixels: 0 };
        assert_eq!(
            set_scanline_impl(&mut st, &mut core_regs, &mut LegacyCursorRegs(&mut cursor_pio), &mut req),
            VBE_ERR_INVALID_RECT
        );
        let mut req = VbeSetScanlineReq { requested: 8185, flags: VBE_SL_BYTES, actual_bytes: 0, actual_pixels: 0 };
        assert_eq!(
            set_scanline_impl(&mut st, &mut core_regs, &mut LegacyCursorRegs(&mut cursor_pio), &mut req),
            VBE_ERR_UNSUPPORTED
        );
        let mut req = VbeSetScanlineReq { requested: 128, flags: VBE_SL_BYTES, actual_bytes: 0, actual_pixels: 0 };
        assert_eq!(
            set_scanline_impl(&mut st, &mut core_regs, &mut LegacyCursorRegs(&mut cursor_pio), &mut req),
            VBE_ERR_INVALID_RECT
        );
    }

    #[test]
    fn dac_format_selection_and_direct_colour_refusal() {
        let mut pio = CoreModelPio::new();
        let mut regs = LegacyCoreRegs::new(&mut pio);

        // An 8bpp mode on the live (unswitchable) route.
        let mut st = core_mode_state();
        st.mode.bpp = 8;
        st.mode.pitch = 64;
        let mut req = VbeSetDacFormatReq { desired_bits: 8, actual_bits: 0 };
        assert_eq!(set_dac_format_impl(&mut st, &mut regs, &mut req), VBE_OK);
        assert_eq!(req.actual_bits, 6);
        let mut get = VbeGetDacFormatReq { actual_bits: 0, switchable: 0 };
        assert_eq!(get_dac_format_impl(&st, &regs, &mut get), VBE_OK);
        assert_eq!(get.actual_bits, 6);
        assert_eq!(get.switchable, 0);

        // A switchable model route: 8 selects 8, 7 falls back to
        // the next lower width, 0 is not a width.
        regs.dac_max_bits = 8;
        let mut req = VbeSetDacFormatReq { desired_bits: 8, actual_bits: 0 };
        assert_eq!(set_dac_format_impl(&mut st, &mut regs, &mut req), VBE_OK);
        assert_eq!(req.actual_bits, 8);
        let mut req = VbeSetDacFormatReq { desired_bits: 7, actual_bits: 0 };
        assert_eq!(set_dac_format_impl(&mut st, &mut regs, &mut req), VBE_OK);
        assert_eq!(req.actual_bits, 6);
        let mut req = VbeSetDacFormatReq { desired_bits: 0, actual_bits: 0 };
        assert_eq!(set_dac_format_impl(&mut st, &mut regs, &mut req), VBE_ERR_INVALID_RECT);
        let mut get = VbeGetDacFormatReq { actual_bits: 0, switchable: 0 };
        assert_eq!(get_dac_format_impl(&st, &regs, &mut get), VBE_OK);
        assert_eq!(get.switchable, 1);

        // Direct colour: the DAC is bypassed, the op is invalid.
        let mut st = core_mode_state();
        st.mode.bpp = 16;
        let mut req = VbeSetDacFormatReq { desired_bits: 6, actual_bits: 0 };
        assert_eq!(set_dac_format_impl(&mut st, &mut regs, &mut req), VBE_ERR_INVALID_MODE);

        // No mode at all.
        let mut st = VbeState::new();
        let mut req = VbeSetDacFormatReq { desired_bits: 6, actual_bits: 0 };
        assert_eq!(set_dac_format_impl(&mut st, &mut regs, &mut req), VBE_ERR_NOT_CONFIGURED);
    }

    #[test]
    fn palette_set_rules_and_get_refusal() {
        let mut pio = CoreModelPio::new();
        let st = core_mode_state();
        // Two entries in spec order (Blue, Green, Red, alignment).
        let payload: [u8; 8] = [0x10, 0x20, 0x30, 0xFF, 0x40, 0x50, 0x60, 0xFF];
        let req = VbeSetPaletteDataReq { first: 254, count: 2, flags: 0, payload_bytes: 8, reserved: 0 };
        assert_eq!(palette_data_validate(&st, &req), Ok(()));
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(set_palette_data_write(&mut regs, &req, &payload), VBE_OK);
        }
        // The DAC is fed Red, Green, Blue per entry, starting at
        // the requested index.
        assert_eq!(pio.port_writes(0x3C8), vec![254]);
        assert_eq!(pio.port_writes(0x3C9), vec![0x30, 0x20, 0x10, 0x60, 0x50, 0x40]);

        let bad = [
            (VbeSetPaletteDataReq { first: 255, count: 2, flags: 0, payload_bytes: 8, reserved: 0 }, VBE_ERR_INVALID_RECT),
            (VbeSetPaletteDataReq { first: 0, count: 0, flags: 0, payload_bytes: 0, reserved: 0 }, VBE_ERR_INVALID_RECT),
            (VbeSetPaletteDataReq { first: 0, count: 2, flags: 0, payload_bytes: 4, reserved: 0 }, VBE_ERR_INVALID_RECT),
            (VbeSetPaletteDataReq { first: 0, count: 2, flags: 0, payload_bytes: 8, reserved: 1 }, VBE_ERR_INVALID_RECT),
            (VbeSetPaletteDataReq { first: 0, count: 2, flags: 0x40, payload_bytes: 8, reserved: 0 }, VBE_ERR_INVALID_RECT),
            (VbeSetPaletteDataReq { first: 0, count: 2, flags: VBE_PAL_SECONDARY, payload_bytes: 8, reserved: 0 }, VBE_ERR_UNSUPPORTED),
        ];
        for (req, want) in bad {
            assert_eq!(palette_data_validate(&st, &req), Err(want));
        }

        // The retrace wait is honoured before any DAC write.
        let mut pio = CoreModelPio::new();
        let req = VbeSetPaletteDataReq {
            first: 0,
            count: 2,
            flags: VBE_PAL_WAIT_RETRACE,
            payload_bytes: 8,
            reserved: 0,
        };
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(set_palette_data_write(&mut regs, &req, &payload), VBE_ERR_HW_TIMEOUT);
        }
        assert!(pio.port_writes(0x3C9).is_empty());
        pio.retrace = true;
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(set_palette_data_write(&mut regs, &req, &payload), VBE_OK);
        }

        // The get is allocated but unimplemented for the whole
        // v1.3 minor, in every state (Decision 6).
        assert_eq!(get_palette_data_impl(&st), VBE_ERR_UNSUPPORTED);
        assert_eq!(get_palette_data_impl(&VbeState::new()), VBE_ERR_UNSUPPORTED);
    }

    #[test]
    fn window_control_and_current_mode_verdicts() {
        // No mode: both refuse as not configured.
        let st = VbeState::new();
        assert_eq!(window_control_impl(&st), VBE_ERR_NOT_CONFIGURED);
        let mut req = VbeGetCurrentModeReq { mode: 0, reserved: 0 };
        assert_eq!(get_current_mode_impl(&st, &mut req), VBE_ERR_NOT_CONFIGURED);

        // A mode is active: the window op gives the spec's exact
        // answer in both its forms, and the current mode reports
        // the registered number with both attribute bits set.
        let st = core_mode_state();
        assert_eq!(window_control_impl(&st), VBE_ERR_INVALID_MODE);
        let mut req = VbeGetCurrentModeReq { mode: 0, reserved: 0 };
        assert_eq!(get_current_mode_impl(&st, &mut req), VBE_OK);
        assert_eq!(req.mode, 0xC112);
        let mut req = VbeGetCurrentModeReq { mode: 0, reserved: 1 };
        assert_eq!(get_current_mode_impl(&st, &mut req), VBE_ERR_INVALID_RECT);
    }

    #[test]
    fn power_state_gating_and_model_round_trip() {
        let mut pio = CoreModelPio::new();
        let mut regs = LegacyCoreRegs::new(&mut pio);
        let set = |state: u32| VbeSetPowerStateReq { state, reserved: 0 };

        // No Trident probed: the family is not configured, in
        // either direction.
        let mut st = surface_state();
        assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &set(VBE_PM_ON)), VBE_ERR_NOT_CONFIGURED);
        let mut get = VbeGetPowerStateReq { supported_mask: 0, current_state: 0, pm_version: 0 };
        assert_eq!(get_power_state_impl(&st, &regs, true, &mut get), VBE_ERR_NOT_CONFIGURED);

        let mut st = core_mode_state();
        // Undefined state value and a reserved field.
        assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &set(3)), VBE_ERR_INVALID_RECT);
        let mut bad = set(VBE_PM_ON);
        bad.reserved = 1;
        assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &bad), VBE_ERR_INVALID_RECT);

        // Unproven route: the mask is empty, leaving ON is
        // refused, staying ON is a no-op success.
        assert_eq!(
            set_power_state_impl(&mut st, &mut regs, false, &set(VBE_PM_STANDBY)),
            VBE_ERR_UNSUPPORTED
        );
        assert_eq!(set_power_state_impl(&mut st, &mut regs, false, &set(VBE_PM_ON)), VBE_OK);
        let mut get = VbeGetPowerStateReq { supported_mask: 0, current_state: 0, pm_version: 0 };
        assert_eq!(get_power_state_impl(&st, &regs, false, &mut get), VBE_OK);
        assert_eq!(get.supported_mask, 0);
        assert_eq!(get.current_state, VBE_PM_ON);
        assert_eq!(get.pm_version, VBE_PM_VERSION);

        // Proven route against the model: the full round-trip the
        // attended silicon leg will exercise.
        {
            let mut regs = LegacyCoreRegs::new(&mut pio);
            assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &set(VBE_PM_STANDBY)), VBE_OK);
        }
        assert_eq!(pio.pm[0x04] & 0x03, 2);
        assert_eq!(pio.gfx[0x23] & 0x03, 1);
        let mut regs = LegacyCoreRegs::new(&mut pio);
        let mut get = VbeGetPowerStateReq { supported_mask: 0, current_state: 0, pm_version: 0 };
        assert_eq!(get_power_state_impl(&st, &regs, true, &mut get), VBE_OK);
        assert_eq!(get.supported_mask, 0x07);
        assert_eq!(get.current_state, VBE_PM_STANDBY);
        assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &set(VBE_PM_OFF)), VBE_OK);
        assert_eq!(
            set_power_state_impl(&mut st, &mut regs, true, &set(VBE_PM_REDUCED_ON)),
            VBE_ERR_UNSUPPORTED
        );
        assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &set(VBE_PM_ON)), VBE_OK);
        let mut get = VbeGetPowerStateReq { supported_mask: 0, current_state: 0, pm_version: 0 };
        assert_eq!(get_power_state_impl(&st, &regs, true, &mut get), VBE_OK);
        assert_eq!(get.current_state, VBE_PM_ON);
    }

    #[test]
    fn phase4_cap_bits_follow_the_route_proof_flags() {
        // In the fullest configuration state the provider can be
        // in — probe, mode, arena, reservation — each Phase 4 bit
        // is exactly its route-proof flag: clear in the shipped
        // build (no route proven yet), set in a qualification
        // build that turns the family's feature on. The bits
        // promise silicon-proven routes, so they must track the
        // flags in both configurations, never drift from them.
        let st = cursor_state();
        let flags = build_caps(&st).caps_flags;
        assert_eq!(
            flags & VBE_CAP_DISPLAY_START,
            if DISPLAY_START_ROUTE_PROVEN { VBE_CAP_DISPLAY_START } else { 0 }
        );
        assert_eq!(
            flags & VBE_CAP_SCANLINE,
            if SCANLINE_ROUTE_PROVEN { VBE_CAP_SCANLINE } else { 0 }
        );
        assert_eq!(
            flags & VBE_CAP_DAC_FORMAT,
            if DAC_ROUTE_PROVEN { VBE_CAP_DAC_FORMAT } else { 0 }
        );
        assert_eq!(
            flags & VBE_CAP_PALETTE,
            if PALETTE_ROUTE_PROVEN { VBE_CAP_PALETTE } else { 0 }
        );
        assert_eq!(
            flags & VBE_CAP_POWER,
            if POWER_ROUTE_PROVEN { VBE_CAP_POWER } else { 0 }
        );
    }

    #[test]
    fn phase5_cap_bits_follow_the_route_proof_flags() {
        // Same contract as the Phase 4 bits: in the fullest
        // configuration state, each Phase 5 bit is exactly its
        // route-proof flag in both build configurations.
        let st = cursor_state();
        let flags = build_caps(&st).caps_flags;
        assert_eq!(
            flags & VBE_CAP_ROP3,
            if ROP3_ROUTE_PROVEN { VBE_CAP_ROP3 } else { 0 }
        );
        assert_eq!(
            flags & VBE_CAP_PATTERN_FILL,
            if PATTERN_FILL_ROUTE_PROVEN { VBE_CAP_PATTERN_FILL } else { 0 }
        );
        assert_eq!(
            flags & VBE_CAP_DRAW_LINE,
            if DRAW_LINE_ROUTE_PROVEN { VBE_CAP_DRAW_LINE } else { 0 }
        );
    }

    #[test]
    fn phase5_ops_refuse_cleanly_before_any_engine() {
        let pf = VbePatternFillReq {
            x: 0, y: 0, w: 8, h: 8,
            fg: 1, bg: 0,
            pattern_lo: 0xFF, pattern_hi: 0,
            flags: 0,
        };
        let ln = VbeDrawLineReq { x0: 0, y0: 0, x1: 8, y1: 0, color: 1, rop: 0 };

        // No mode committed.
        let mut st = VbeState::new();
        assert_eq!(pattern_fill_impl(&mut st, &pf), VBE_ERR_NOT_CONFIGURED);
        assert_eq!(draw_line_impl(&mut st, &ln), VBE_ERR_NOT_CONFIGURED);

        // A latched fault beats configuration.
        let mut st = surface_state();
        st.hw_fault = true;
        assert_eq!(pattern_fill_impl(&mut st, &pf), VBE_ERR_HW_TIMEOUT);
        assert_eq!(draw_line_impl(&mut st, &ln), VBE_ERR_HW_TIMEOUT);

        // Configured: unknown pattern flags, an out-of-mode
        // pattern rect, and a diagonal line are all refused
        // before any engine or framebuffer access — the
        // fixture's lfb_lin is not a real buffer, so reaching
        // the drawing code would fault this test outright.
        let mut st = surface_state();
        let bad_pf = VbePatternFillReq { flags: 0x8000_0000, ..pf };
        assert_eq!(pattern_fill_impl(&mut st, &bad_pf), VBE_ERR_INVALID_RECT);
        let oob_pf = VbePatternFillReq { x: 60, w: 16, ..pf };
        assert_eq!(pattern_fill_impl(&mut st, &oob_pf), VBE_ERR_INVALID_RECT);
        let diag = VbeDrawLineReq { x0: 0, y0: 0, x1: 8, y1: 8, color: 1, rop: 0 };
        assert_eq!(draw_line_impl(&mut st, &diag), VBE_ERR_INVALID_RECT);
        // An axis-aligned line that leaves the mode is refused
        // by the fill dispatch's bounds check, not clipped.
        let oob_ln = VbeDrawLineReq { x0: 0, y0: 0, x1: 100, y1: 0, color: 1, rop: 0 };
        assert_eq!(draw_line_impl(&mut st, &oob_ln), VBE_ERR_INVALID_RECT);
    }

    #[test]
    fn phase4_ops_answer_hw_timeout_while_fault_latched() {
        let mut pio = CoreModelPio::new();
        let mut regs = LegacyCoreRegs::new(&mut pio);
        let mut st = core_mode_state();
        st.hw_fault = true;
        let ds = VbeSetDisplayStartReq { offset: 0, flags: 0, reserved: 0 };
        assert_eq!(set_display_start_impl(&mut st, &mut regs, &ds), VBE_ERR_HW_TIMEOUT);
        let mut cm = VbeGetCurrentModeReq { mode: 0, reserved: 0 };
        assert_eq!(get_current_mode_impl(&st, &mut cm), VBE_ERR_HW_TIMEOUT);
        assert_eq!(window_control_impl(&st), VBE_ERR_HW_TIMEOUT);
        let pm = VbeSetPowerStateReq { state: VBE_PM_ON, reserved: 0 };
        assert_eq!(set_power_state_impl(&mut st, &mut regs, true, &pm), VBE_ERR_HW_TIMEOUT);
        assert_eq!(get_palette_data_impl(&st), VBE_ERR_HW_TIMEOUT);
    }
}
