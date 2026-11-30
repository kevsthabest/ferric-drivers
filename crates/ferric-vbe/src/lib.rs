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

use abi::vbe_abi::{
    FERRIC_VBE_ABI_VERSION, VBE_ACCEL_SW, VBE_ACCEL_TRIDENT_8820, VBE_CAP_BIT_BLT,
    VBE_CAP_FILL_RECT, VBE_CAP_HW_TRIDENT_2D, VBE_CAP_LFB_MAPPED, VBE_CAP_PM32_API,
    VBE_CAP_SURFACES, VBE_CAP_SW_2D, VBE_CAP_RGB555_SW, VBE_CAP_UPLOAD, VBE_ERR_BUSY, VBE_ERR_HW_TIMEOUT, VBE_ERR_INVALID_MODE, VBE_ERR_INVALID_PTR,
    VBE_ERR_INVALID_RECT, VBE_ERR_MAP_FAILED, VBE_ERR_NOT_CONFIGURED, VBE_ERR_UNSUPPORTED, VBE_OK, VbeBlitReq,
    VbeBlitSurfaceReq, VbeCaps, VbeConfigureArenaReq, VbeCreateSurfaceReq, VbeDestroySurfaceReq,
    VbeFillReq, VbeModeDesc, VbeUploadReq, VbeUploadSurfaceReq,
};
use core::cell::UnsafeCell;
use trident_2d::{
    Accel2d, LiveMmioBus, TRIDENT_MMIO_PAGES, Trident2dEngine, TridentPciInfo, VgaPio,
};
use vram_arena::{SurfaceHandle, VramArena};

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
        }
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
    // valid for the mode that remains in force.
    st.arena.invalidate();
    st.mode = desc;
    VBE_OK
}

/// V86/PM32 API `AX=0x0003`: solid-color rectangle fill from [`VbeFillReq`] at `req_lin`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vbe_jlm_fill_rect(req_lin: u32, is_pm32: u32) -> u32 {
    if !is_valid_caller_buf(req_lin, VbeFillReq::SIZE as u32, is_pm32 != 0) {
        return VBE_ERR_INVALID_PTR;
    }
    let req = unsafe { core::ptr::read_unaligned(req_lin as *const VbeFillReq) };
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

    if st.mmio_lin != 0 && st.trident.is_hw_ready() {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        match st.trident.fill_rect(&mut bus, &st.mode, &req) {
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
    match sw_2d::sw_fill_rect(lfb, &st.mode, &req) {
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
    if req.w == 0 || req.h == 0 || (req.src_x == req.dst_x && req.src_y == req.dst_y) {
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
    match st.arena.configure(
        scanout_reserved,
        req.offscreen_offset,
        req.offscreen_size,
        st.lfb_mapped_size,
    ) {
        Ok(()) => VBE_OK,
        Err(code) => code,
    }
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
        return match st.trident.release_hw(&mut bus) {
            Ok(()) => {
                st.hw_fault = false;
                match st.clear_lfb_mapping() {
                    // The mode is torn down, so its surfaces die
                    // with it; a failed release above leaves both
                    // the mode and its surfaces in force.
                    Ok(()) => {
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
    if st.mmio_lin != 0 {
        let mut bus = LiveMmioBus::new(st.mmio_lin);
        let _ = st.trident.release_hw(&mut bus);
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
}
