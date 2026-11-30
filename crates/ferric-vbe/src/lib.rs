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
    VBE_CAP_SW_2D, VBE_CAP_RGB555_SW, VBE_CAP_UPLOAD, VBE_ERR_BUSY, VBE_ERR_HW_TIMEOUT, VBE_ERR_INVALID_MODE, VBE_ERR_INVALID_PTR,
    VBE_ERR_MAP_FAILED, VBE_ERR_NOT_CONFIGURED, VBE_ERR_UNSUPPORTED, VBE_OK, VbeBlitReq,
    VbeCaps, VbeFillReq, VbeModeDesc, VbeUploadReq,
};
use core::cell::UnsafeCell;
use trident_2d::{
    Accel2d, LiveMmioBus, TRIDENT_MMIO_PAGES, Trident2dEngine, TridentPciInfo, VgaPio,
};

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
                    Ok(()) => VBE_OK,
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
        Ok(()) => VBE_OK,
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
}
