//! Portable VBE + 2D Acceleration JLM ABI (`VBE.JLM`, DDB device ID `0xFD04`).
//!
//! Standalone, `#![no_std]`, `#[repr(C)]` binary contract shared between
//! `VBE.JLM` and real-mode (V86) or 32-bit protected-mode (DPMI/DJGPP) clients
//! such as an SDL3 DOS video backend.

/// JEMM DDB device ID reserved for the standalone VBE + 2D Acceleration JLM (`VBE.JLM`).
pub const FERRIC_VBE_DDB_ID: u16 = 0xFD04;

/// Portable VBE JLM ABI version (`major << 16 | minor`): v1.2.
pub const FERRIC_VBE_ABI_VERSION: u32 = 0x0001_0002;

/// V86 / PM32 API opcodes dispatched via `INT 2Fh AX=1684h BX=0xFD04` entry point.
/// - `AX = 0x0000`: Ping -> `AX = 0x0001`, `BX = 0xFD04`
/// - `AX = 0x0001`: GetCaps (`ES:DI` in V86, flat `EDI` in PM32 -> [`VbeCaps`])
/// - `AX = 0x0002`: SetLfb (`ES:DI` in V86, flat `EDI` in PM32 -> [`VbeModeDesc`])
/// - `AX = 0x0003`: FillRect (`ES:DI` in V86, flat `EDI` in PM32 -> [`VbeFillReq`])
/// - `AX = 0x0004`: BitBlt (`ES:DI` in V86, flat `EDI` in PM32 -> [`VbeBlitReq`])
/// - `AX = 0x0005`: Sync (wait for hardware 2D engine idle)
/// - `AX = 0x0006`: ReleaseHw (sync GE and disable MMIO bit before `INT 10h` mode switch)
/// - `AX = 0x0008`: CreateSurface (-> [`VbeCreateSurfaceReq`], fills `handle`)
/// - `AX = 0x0009`: DestroySurface (-> [`VbeDestroySurfaceReq`])
/// - `AX = 0x000A`: BlitSurface (-> [`VbeBlitSurfaceReq`])
/// - `AX = 0x000B`: UploadSurface (-> [`VbeUploadSurfaceReq`] + inline payload)
/// - `AX = 0x000C`: ConfigureArena (-> [`VbeConfigureArenaReq`])
/// - `AX = 0x000D`: CursorAcquire (-> [`VbeCursorAcquireReq`] + inline image)
/// - `AX = 0x000E`: CursorSetImage (-> [`VbeCursorSetImageReq`] + inline image)
/// - `AX = 0x000F`: CursorSetColors (-> [`VbeCursorColorsReq`])
/// - `AX = 0x0010`: CursorMove (-> [`VbeCursorMoveReq`])
/// - `AX = 0x0011`: CursorShow (no request block)
/// - `AX = 0x0012`: CursorHide (no request block)
/// - `AX = 0x0013`: CursorRelease (no request block)
pub const VBE_OP_PING: u16 = 0x0000;
pub const VBE_OP_GET_CAPS: u16 = 0x0001;
pub const VBE_OP_SET_LFB: u16 = 0x0002;
pub const VBE_OP_FILL_RECT: u16 = 0x0003;
pub const VBE_OP_BIT_BLT: u16 = 0x0004;
pub const VBE_OP_SYNC: u16 = 0x0005;
pub const VBE_OP_RELEASE_HW: u16 = 0x0006;
/// Synchronous packed upload with inline conventional-memory payload.
pub const VBE_OP_UPLOAD: u16 = 0x0007;
/// Allocate an offscreen surface in the configured VRAM arena (v1.1).
pub const VBE_OP_CREATE_SURFACE: u16 = 0x0008;
/// Release a surface handle obtained from CreateSurface (v1.1).
pub const VBE_OP_DESTROY_SURFACE: u16 = 0x0009;
/// Present a surface rectangle onto the visible surface (v1.1).
pub const VBE_OP_BLIT_SURFACE: u16 = 0x000A;
/// Synchronous packed upload into an offscreen surface (v1.1).
pub const VBE_OP_UPLOAD_SURFACE: u16 = 0x000B;
/// Supply the firmware offscreen fields for the active mode so the
/// driver can verify and configure the surface arena (v1.1).
pub const VBE_OP_CONFIGURE_ARENA: u16 = 0x000C;
/// Acquire the hardware cursor session: colours plus the 1024-byte
/// cursor image as an inline payload (v1.2).
pub const VBE_OP_CURSOR_ACQUIRE: u16 = 0x000D;
/// Replace the cursor image of the held session (inline payload, v1.2).
pub const VBE_OP_CURSOR_SET_IMAGE: u16 = 0x000E;
/// Replace the two cursor colours of the held session (v1.2).
pub const VBE_OP_CURSOR_SET_COLORS: u16 = 0x000F;
/// Move the cursor to a post-hotspot top-left position (v1.2).
pub const VBE_OP_CURSOR_MOVE: u16 = 0x0010;
/// Show the cursor at its last moved-to position (v1.2).
pub const VBE_OP_CURSOR_SHOW: u16 = 0x0011;
/// Hide the cursor without releasing the session (v1.2).
pub const VBE_OP_CURSOR_HIDE: u16 = 0x0012;
/// Release the cursor session, restoring the saved CRTC state (v1.2).
pub const VBE_OP_CURSOR_RELEASE: u16 = 0x0013;

/// Status codes returned in `EAX` / `AX` by `VBE.JLM` operations.
pub const VBE_OK: u32 = 0;
pub const VBE_ERR_INVALID_PTR: u32 = 1;
pub const VBE_ERR_NOT_CONFIGURED: u32 = 2;
pub const VBE_ERR_INVALID_MODE: u32 = 3;
pub const VBE_ERR_INVALID_RECT: u32 = 4;
pub const VBE_ERR_MAP_FAILED: u32 = 5;
pub const VBE_ERR_UNSUPPORTED: u32 = 6;
pub const VBE_ERR_HW_TIMEOUT: u32 = 7;
/// A nested API call was rejected before touching the shared driver stack.
pub const VBE_ERR_BUSY: u32 = 8;
/// The surface handle does not name a live surface: destroyed, never
/// issued, wrong serial, or invalidated by a mode change (v1.1).
pub const VBE_ERR_STALE_HANDLE: u32 = 9;
/// The surface table is full or no free arena range fits the
/// request (v1.1).
pub const VBE_ERR_NO_SURFACE_SPACE: u32 = 10;

/// `VbeCaps.caps_flags` bit definitions.
pub const VBE_CAP_SW_2D: u32 = 1 << 0;
pub const VBE_CAP_HW_TRIDENT_2D: u32 = 1 << 1;
pub const VBE_CAP_FILL_RECT: u32 = 1 << 2;
pub const VBE_CAP_BIT_BLT: u32 = 1 << 3;
pub const VBE_CAP_LFB_MAPPED: u32 = 1 << 4;
pub const VBE_CAP_PM32_API: u32 = 1 << 5;
/// Software backend accepts 15-bit RGB555 in two-byte packed storage.
pub const VBE_CAP_RGB555_SW: u32 = 1 << 6;
/// Provider accepts bounded packed uploads to the visible surface.
pub const VBE_CAP_UPLOAD: u32 = 1 << 7;
/// Provider accepts the v1.1 surface ops against a configured arena.
/// One bit covers all four surface ops; it is set only while an
/// arena is configured for the active mode, and it promises working
/// ops, not a hardware engine — the software path alone justifies it.
pub const VBE_CAP_SURFACES: u32 = 1 << 8;
/// Provider offers the v1.2 hardware cursor ops. Set only while a
/// Trident is probed, a mode is active, and the driver-owned cursor
/// reservation is held in the configured arena — so, like the
/// surface bit, it is configuration state, not a static property of
/// the build, and a client never discovers a missing reservation by
/// failing a CursorAcquire.
pub const VBE_CAP_HW_CURSOR: u32 = 1 << 9;
/// Maximum inline payload, excluding the upload header.
pub const VBE_UPLOAD_MAX_BYTES: u32 = 4096;
/// Fixed size of the chipset-native cursor image carried inline by
/// the cursor acquire / set-image ops (64x64, two-colour).
pub const VBE_CURSOR_IMAGE_BYTES: u32 = 1024;

/// `VbeCaps.accel_backend` values.
pub const VBE_ACCEL_NONE: u8 = 0;
pub const VBE_ACCEL_SW: u8 = 1;
pub const VBE_ACCEL_TRIDENT_8820: u8 = 2;

/// Standard raster operation codes (Windows ROP3 subset).
pub const VBE_ROP_SRCCOPY: u32 = 0xCC;
pub const VBE_ROP_PATCOPY: u32 = 0xF0;

/// Maximum LFB size accepted by `SetLfb` (32 MiB ceiling).
pub const VBE_MAX_LFB_SIZE: u32 = 32 * 1024 * 1024;

/// Linear Framebuffer mode descriptor passed to `VBE_OP_SET_LFB`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeModeDesc {
    /// Horizontal resolution in pixels (1..=4096).
    pub width: u16,
    /// Vertical resolution in pixels (1..=4096).
    pub height: u16,
    /// Scanline stride in bytes (`>= width * bytes_per_pixel`).
    pub pitch: u32,
    /// Bits per pixel (`8`, `15`, `16`, `24`, or `32`); 15 occupies two bytes.
    pub bpp: u8,
    /// Red channel bit shift (e.g. 11 for RGB565, 16 for XRGB8888).
    /// Informational only: no driver path currently reads this
    /// field, so callers must not rely on it being honoured.
    pub red_shift: u8,
    /// Green channel bit shift (e.g. 5 for RGB565, 8 for XRGB8888).
    /// Informational only: no driver path currently reads this
    /// field, so callers must not rely on it being honoured.
    pub green_shift: u8,
    /// Blue channel bit shift (e.g. 0 for RGB565/XRGB8888).
    /// Informational only: no driver path currently reads this
    /// field, so callers must not rely on it being honoured.
    pub blue_shift: u8,
    /// Physical base address of the VBE Linear Framebuffer (4 KiB aligned).
    pub lfb_phys: u32,
    /// Total LFB size in bytes (`>= pitch * height`, `<= VBE_MAX_LFB_SIZE`).
    pub lfb_size: u32,
    /// VBE mode number (informational, e.g. `0x4118`).
    pub mode_num: u16,
    /// Reserved for future flags; must be 0.
    pub reserved: u16,
}

impl VbeModeDesc {
    pub const SIZE: usize = 24;

    pub const fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            pitch: 0,
            bpp: 0,
            red_shift: 0,
            green_shift: 0,
            blue_shift: 0,
            lfb_phys: 0,
            lfb_size: 0,
            mode_num: 0,
            reserved: 0,
        }
    }

    /// Returns bytes per pixel for supported packed-pixel formats, or `None`.
    #[inline]
    pub const fn bytes_per_pixel(&self) -> Option<u32> {
        match self.bpp {
            8 => Some(1),
            15 | 16 => Some(2),
            24 => Some(3),
            32 => Some(4),
            _ => None,
        }
    }

    /// Validates dimensions, stride, bpp, and physical LFB bounds with checked arithmetic.
    pub const fn validate(&self) -> Result<(), u32> {
        if self.width == 0 || self.height == 0 || self.width > 4096 || self.height > 4096 {
            return Err(VBE_ERR_INVALID_MODE);
        }
        let Some(bytes_pp) = self.bytes_per_pixel() else {
            return Err(VBE_ERR_INVALID_MODE);
        };
        let Some(min_pitch) = (self.width as u32).checked_mul(bytes_pp) else {
            return Err(VBE_ERR_INVALID_MODE);
        };
        if self.pitch < min_pitch {
            return Err(VBE_ERR_INVALID_MODE);
        }
        let Some(min_size) = self.pitch.checked_mul(self.height as u32) else {
            return Err(VBE_ERR_INVALID_MODE);
        };
        if self.lfb_phys == 0 || (self.lfb_phys & 0x0FFF) != 0 {
            return Err(VBE_ERR_INVALID_MODE);
        }
        if self.lfb_size < min_size || self.lfb_size > VBE_MAX_LFB_SIZE {
            return Err(VBE_ERR_INVALID_MODE);
        }
        // The mapping helper commits whole pages, not just the visible bytes.
        // Never map a low-memory aperture through the packed LFB API.
        let rounded_size = (self.lfb_size + 4095) & !4095;
        if self.lfb_phys < 0x0010_0000
            || self.lfb_phys.checked_add(rounded_size).is_none()
        {
            return Err(VBE_ERR_INVALID_MODE);
        }
        Ok(())
    }
}

/// Capabilities and active state descriptor filled by `VBE_OP_GET_CAPS`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeCaps {
    /// ABI version (`FERRIC_VBE_ABI_VERSION`).
    pub abi_version: u32,
    /// Bitmask of `VBE_CAP_*` flags.
    pub caps_flags: u32,
    /// Detected PCI display controller vendor ID (e.g. `0x1023`), or `0`.
    pub pci_vendor: u16,
    /// Detected PCI display controller device ID (e.g. `0x8820`), or `0`.
    pub pci_device: u16,
    /// PCI revision ID.
    pub pci_rev: u8,
    /// Active 2D accelerator backend (`VBE_ACCEL_*`).
    pub accel_backend: u8,
    /// Reserved (0).
    pub reserved: u16,
    /// Physical base address of 2D GE MMIO BAR (e.g. Trident BAR1), or `0`.
    pub mmio_phys: u32,
    /// Currently configured LFB physical address, or `0`.
    pub lfb_phys: u32,
    /// Currently configured LFB size in bytes, or `0`.
    pub lfb_size: u32,
    /// Active mode width in pixels.
    pub width: u16,
    /// Active mode height in pixels.
    pub height: u16,
    /// Active mode pitch in bytes.
    pub pitch: u32,
    /// Active mode bits per pixel.
    pub bpp: u8,
    /// Padding to 4-byte alignment.
    pub pad: [u8; 3],
}

impl VbeCaps {
    pub const SIZE: usize = 40;

    pub const fn empty() -> Self {
        Self {
            abi_version: FERRIC_VBE_ABI_VERSION,
            caps_flags: 0,
            pci_vendor: 0,
            pci_device: 0,
            pci_rev: 0,
            accel_backend: VBE_ACCEL_NONE,
            reserved: 0,
            mmio_phys: 0,
            lfb_phys: 0,
            lfb_size: 0,
            width: 0,
            height: 0,
            pitch: 0,
            bpp: 0,
            pad: [0; 3],
        }
    }
}

/// Solid-color rectangle fill request passed to `VBE_OP_FILL_RECT`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeFillReq {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    /// Packed pixel color in the active mode's native format (low 8/16/24/32 bits used).
    pub color: u32,
    /// Raster operation (0 or `VBE_ROP_PATCOPY` / `VBE_ROP_SRCCOPY` for solid fill).
    pub rop: u32,
}

impl VbeFillReq {
    pub const SIZE: usize = 16;

    /// Validates that the rectangle lies completely within `mode`'s dimensions.
    pub const fn validate_bounds(&self, mode: &VbeModeDesc) -> Result<(), u32> {
        let Some(x_end) = (self.x as u32).checked_add(self.w as u32) else {
            return Err(VBE_ERR_INVALID_RECT);
        };
        let Some(y_end) = (self.y as u32).checked_add(self.h as u32) else {
            return Err(VBE_ERR_INVALID_RECT);
        };
        if x_end > mode.width as u32 || y_end > mode.height as u32 {
            return Err(VBE_ERR_INVALID_RECT);
        }
        Ok(())
    }
}

/// Screen-to-screen BitBLT request passed to `VBE_OP_BIT_BLT`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeBlitReq {
    pub src_x: u16,
    pub src_y: u16,
    pub dst_x: u16,
    pub dst_y: u16,
    pub w: u16,
    pub h: u16,
    /// Raster operation (0 or `VBE_ROP_SRCCOPY` for straight copy).
    pub rop: u32,
}

impl VbeBlitReq {
    pub const SIZE: usize = 16;

    /// Validates that both source and destination rectangles lie within `mode`'s dimensions.
    pub const fn validate_bounds(&self, mode: &VbeModeDesc) -> Result<(), u32> {
        let Some(sx_end) = (self.src_x as u32).checked_add(self.w as u32) else {
            return Err(VBE_ERR_INVALID_RECT);
        };
        let Some(sy_end) = (self.src_y as u32).checked_add(self.h as u32) else {
            return Err(VBE_ERR_INVALID_RECT);
        };
        let Some(dx_end) = (self.dst_x as u32).checked_add(self.w as u32) else {
            return Err(VBE_ERR_INVALID_RECT);
        };
        let Some(dy_end) = (self.dst_y as u32).checked_add(self.h as u32) else {
            return Err(VBE_ERR_INVALID_RECT);
        };
        if sx_end > mode.width as u32
            || sy_end > mode.height as u32
            || dx_end > mode.width as u32
            || dy_end > mode.height as u32
        {
            return Err(VBE_ERR_INVALID_RECT);
        }
        Ok(())
    }
}

/// Fixed header followed immediately by native-format, tightly packed pixels.
/// No nested pointer, arbitrary stride, or destination physical address.
/// The request is synchronous; the caller may reuse its buffer on return.
///
/// `payload_bytes` is trusted: it is cross-checked against
/// `w * h * bytes_per_pixel`, capped at [`VBE_UPLOAD_MAX_BYTES`], and
/// the whole packet must lie inside conventional memory — but the
/// driver cannot verify the caller's buffer is actually that long,
/// so a caller that overstates it will have neighbouring memory
/// painted to the screen. Callers must size the claim to their real
/// transfer buffer.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeUploadReq {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub payload_bytes: u32,
    pub reserved: u32,
}
impl VbeUploadReq {
    pub const SIZE: usize = 16;
    pub const fn validate(&self, mode: &VbeModeDesc) -> Result<u32, u32> {
        let Some(bytes) = mode.bytes_per_pixel() else {
            return Err(VBE_ERR_INVALID_MODE);
        };
        validate_upload_rect(
            self.x, self.y, self.w, self.h,
            self.payload_bytes, self.reserved,
            mode.width, mode.height, bytes,
        )
    }
}

/// Shared geometry/payload validation for the two upload requests
/// (op 7 to the visible surface, op 11 into an offscreen surface).
/// The ops differ only in what bounds the destination rectangle and
/// where the bytes land, so their acceptance rules live in exactly
/// one place and cannot drift apart. Returns the packed row size.
const fn validate_upload_rect(
    x: u16, y: u16, w: u16, h: u16,
    payload_bytes: u32, reserved: u32,
    bounds_w: u16, bounds_h: u16, bytes_pp: u32,
) -> Result<u32, u32> {
    if reserved != 0 || w == 0 || h == 0
        || x as u32 + w as u32 > bounds_w as u32
        || y as u32 + h as u32 > bounds_h as u32 {
        return Err(VBE_ERR_INVALID_RECT);
    }
    let Some(row) = (w as u32).checked_mul(bytes_pp) else {
        return Err(VBE_ERR_INVALID_RECT);
    };
    let Some(total) = row.checked_mul(h as u32) else {
        return Err(VBE_ERR_INVALID_RECT);
    };
    if total != payload_bytes || total > VBE_UPLOAD_MAX_BYTES {
        return Err(VBE_ERR_INVALID_RECT);
    }
    Ok(row)
}

/// CreateSurface request (op 8); on success the driver fills `handle`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeCreateSurfaceReq {
    pub width: u16,
    pub height: u16,
    /// Must be 0 in v1.1.
    pub flags: u32,
    /// Out: opaque surface handle (arena slot + serial). 0 on failure.
    pub handle: u64,
}

impl VbeCreateSurfaceReq {
    pub const SIZE: usize = 16;
}

/// DestroySurface request (op 9).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeDestroySurfaceReq {
    pub handle: u64,
}

impl VbeDestroySurfaceReq {
    pub const SIZE: usize = 8;
}

/// BlitSurface request (op 10): surface rectangle to visible-surface rectangle.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeBlitSurfaceReq {
    pub handle: u64,
    pub src_x: u16,
    pub src_y: u16,
    pub dst_x: u16,
    pub dst_y: u16,
    pub w: u16,
    pub h: u16,
    /// Raster operation (0 or `VBE_ROP_SRCCOPY` in v1.1).
    pub rop: u32,
}

impl VbeBlitSurfaceReq {
    pub const SIZE: usize = 24;

    /// The rectangle half of this request is an ordinary BitBlt; the
    /// arena supplies the surface-side validation and translation.
    pub const fn to_blit_req(&self) -> VbeBlitReq {
        VbeBlitReq {
            src_x: self.src_x,
            src_y: self.src_y,
            dst_x: self.dst_x,
            dst_y: self.dst_y,
            w: self.w,
            h: self.h,
            rop: self.rop,
        }
    }
}

/// UploadSurface request (op 11): fixed header followed immediately
/// by native-format, tightly packed pixels, exactly like op 7.
/// `x`/`y` address the destination rectangle inside the surface.
/// The same trust caveat as [`VbeUploadReq`] applies: `payload_bytes`
/// is cross-checked against the rectangle, but the driver cannot
/// verify the caller's buffer is actually that long.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeUploadSurfaceReq {
    pub handle: u64,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub payload_bytes: u32,
    /// Must be 0 in v1.1.
    pub reserved: u32,
}

impl VbeUploadSurfaceReq {
    pub const SIZE: usize = 24;

    /// Validate against the destination surface's dimensions and
    /// pixel size, through the same rules as the visible upload.
    pub const fn validate(&self, surface_w: u16, surface_h: u16, bytes_pp: u32) -> Result<u32, u32> {
        validate_upload_rect(
            self.x, self.y, self.w, self.h,
            self.payload_bytes, self.reserved,
            surface_w, surface_h, bytes_pp,
        )
    }
}

/// ConfigureArena request (op 12): the firmware mode-information
/// fields for the active mode, supplied by the client that
/// enumerated them.
///
/// This op exists because `VbeModeDesc` predates surfaces and its
/// layout is frozen by v1.0: SetLfb never carried the firmware
/// offscreen fields, and there is no room to add them without
/// breaking the struct every v1.0 client passes. So the fields
/// arrive on their own op, after SetLfb, and the driver cross-checks
/// them against the mapped aperture and the reserved scanout page
/// set before the arena accepts any allocation. Until a
/// ConfigureArena succeeds for the active mode, the arena stays
/// unconfigured and the surface ops return `VBE_ERR_NOT_CONFIGURED`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeConfigureArenaReq {
    /// Firmware `OffScreenMemOffset`: first byte not reserved for scanout.
    pub offscreen_offset: u32,
    /// Firmware `OffScreenMemSize`, converted by the caller to bytes
    /// (the mode information block reports it in KiB units).
    pub offscreen_size: u32,
    /// Firmware `NumberOfImagePages` for the active mode (at least 1).
    pub image_pages: u16,
    /// Must be 0 in v1.1.
    pub reserved: u16,
}

impl VbeConfigureArenaReq {
    pub const SIZE: usize = 12;
}

/// CursorAcquire request (op 0x0D): fixed header followed immediately
/// by the [`VBE_CURSOR_IMAGE_BYTES`]-byte chipset-native cursor image
/// (64x64 two-colour, MSB-first, swapped source/mask, interleaved
/// every 32 bits — the layout the hardware consumes; the driver does
/// not reinterpret its bitplanes). Acquisition starts the cursor
/// hidden; CursorMove or CursorShow displays it.
///
/// Colours are `0x00RRGGBB`. Only the low three bytes of each colour
/// are stored by the hardware: silicon qualification (PLAN.md
/// Phase 3) showed the fourth byte slot stores nothing, so the top
/// byte is ignored, never an alpha channel.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeCursorAcquireReq {
    /// Foreground colour (`0x00RRGGBB`, top byte not stored).
    pub fg: u32,
    /// Background colour (`0x00RRGGBB`, top byte not stored).
    pub bg: u32,
    /// Must be 0 in v1.2.
    pub reserved: u32,
}

impl VbeCursorAcquireReq {
    pub const SIZE: usize = 12;
}

/// CursorSetImage request (op 0x0E): fixed header followed
/// immediately by the replacement cursor image
/// ([`VBE_CURSOR_IMAGE_BYTES`] bytes, same layout as acquire).
/// Replacing the image hides the cursor; it reappears on the next
/// CursorMove or CursorShow.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeCursorSetImageReq {
    /// Must be 0 in v1.2.
    pub reserved: u32,
}

impl VbeCursorSetImageReq {
    pub const SIZE: usize = 4;
}

/// CursorSetColors request (op 0x0F): replace the held session's
/// colours. Same colour encoding as [`VbeCursorAcquireReq`]: the
/// top byte of each value is not stored by the hardware.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeCursorColorsReq {
    /// Foreground colour (`0x00RRGGBB`, top byte not stored).
    pub fg: u32,
    /// Background colour (`0x00RRGGBB`, top byte not stored).
    pub bg: u32,
    /// Must be 0 in v1.2.
    pub reserved: u32,
}

impl VbeCursorColorsReq {
    pub const SIZE: usize = 12;
}

/// CursorMove request (op 0x10): position the cursor's top-left
/// corner, after the client has subtracted its hotspot. Partially
/// offscreen positions (negative, but by less than the 64-pixel
/// cursor size) are shown clipped via the hardware offsets; a fully
/// offscreen position hides the cursor. Moving also shows the
/// cursor if it was hidden.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VbeCursorMoveReq {
    pub x: i32,
    pub y: i32,
    /// Must be 0 in v1.2.
    pub reserved: u32,
}

impl VbeCursorMoveReq {
    pub const SIZE: usize = 12;
}

/// Check whether a provider's VBE ABI version satisfies `(req_major, req_minor)`.
#[inline]
pub const fn vbe_abi_compatible(provider_ver: u32, req_major: u16, req_minor: u16) -> bool {
    let prov_major = (provider_ver >> 16) as u16;
    let prov_minor = (provider_ver & 0xFFFF) as u16;
    prov_major == req_major && prov_minor >= req_minor
}

// Compile-time layout invariants (verified on both i386-unknown-none and host targets).
const _: () = {
    assert!(core::mem::size_of::<VbeModeDesc>() == VbeModeDesc::SIZE);
    assert!(core::mem::align_of::<VbeModeDesc>() == 4);
    assert!(core::mem::size_of::<VbeCaps>() == VbeCaps::SIZE);
    assert!(core::mem::align_of::<VbeCaps>() == 4);
    assert!(core::mem::size_of::<VbeFillReq>() == VbeFillReq::SIZE);
    assert!(core::mem::align_of::<VbeFillReq>() == 4);
    assert!(core::mem::size_of::<VbeUploadReq>() == VbeUploadReq::SIZE);
    assert!(core::mem::align_of::<VbeUploadReq>() == 4);
    assert!(core::mem::size_of::<VbeBlitReq>() == VbeBlitReq::SIZE);
    assert!(core::mem::align_of::<VbeBlitReq>() == 4);
    assert!(core::mem::size_of::<VbeCreateSurfaceReq>() == VbeCreateSurfaceReq::SIZE);
    assert!(core::mem::size_of::<VbeDestroySurfaceReq>() == VbeDestroySurfaceReq::SIZE);
    assert!(core::mem::size_of::<VbeBlitSurfaceReq>() == VbeBlitSurfaceReq::SIZE);
    assert!(core::mem::size_of::<VbeUploadSurfaceReq>() == VbeUploadSurfaceReq::SIZE);
    assert!(core::mem::size_of::<VbeConfigureArenaReq>() == VbeConfigureArenaReq::SIZE);
    assert!(core::mem::align_of::<VbeConfigureArenaReq>() == 4);
    assert!(core::mem::size_of::<VbeCursorAcquireReq>() == VbeCursorAcquireReq::SIZE);
    assert!(core::mem::align_of::<VbeCursorAcquireReq>() == 4);
    assert!(core::mem::size_of::<VbeCursorSetImageReq>() == VbeCursorSetImageReq::SIZE);
    assert!(core::mem::align_of::<VbeCursorSetImageReq>() == 4);
    assert!(core::mem::size_of::<VbeCursorColorsReq>() == VbeCursorColorsReq::SIZE);
    assert!(core::mem::align_of::<VbeCursorColorsReq>() == 4);
    assert!(core::mem::size_of::<VbeCursorMoveReq>() == VbeCursorMoveReq::SIZE);
    assert!(core::mem::align_of::<VbeCursorMoveReq>() == 4);
    // The handle-bearing requests contain a u64, whose alignment is
    // 4 on i386 and 8 on 64-bit hosts; their field offsets and sizes
    // (asserted above) are identical either way, and every dispatcher
    // path accesses them unaligned, so no single alignment value is
    // part of the contract.
    assert!(core::mem::align_of::<VbeCreateSurfaceReq>() <= 8);
    assert!(core::mem::align_of::<VbeDestroySurfaceReq>() <= 8);
    assert!(core::mem::align_of::<VbeBlitSurfaceReq>() <= 8);
    assert!(core::mem::align_of::<VbeUploadSurfaceReq>() <= 8);
};

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of;

    fn sample_mode_640x480x32() -> VbeModeDesc {
        VbeModeDesc {
            width: 640,
            height: 480,
            pitch: 640 * 4,
            bpp: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
            lfb_phys: 0xE000_0000,
            lfb_size: 640 * 480 * 4,
            mode_num: 0x4112,
            reserved: 0,
        }
    }

    #[test]
    fn vbe_abi_struct_sizes_and_constants() {
        assert_eq!(FERRIC_VBE_DDB_ID, 0xFD04);
        assert_eq!(FERRIC_VBE_ABI_VERSION, 0x0001_0002);
        assert_eq!(size_of::<VbeModeDesc>(), 24);
        assert_eq!(size_of::<VbeCaps>(), 40);
        assert_eq!(size_of::<VbeFillReq>(), 16);
        assert_eq!(size_of::<VbeBlitReq>(), 16);
        // The minor bumps keep serving v1.0 clients and satisfy
        // clients that require minor 1 or 2.
        assert!(vbe_abi_compatible(FERRIC_VBE_ABI_VERSION, 1, 0));
        assert!(vbe_abi_compatible(FERRIC_VBE_ABI_VERSION, 1, 1));
        assert!(vbe_abi_compatible(FERRIC_VBE_ABI_VERSION, 1, 2));
        assert!(!vbe_abi_compatible(FERRIC_VBE_ABI_VERSION, 2, 0));
    }

    #[test]
    fn cursor_abi_constants_and_layouts() {
        assert_eq!(VBE_OP_CURSOR_ACQUIRE, 0x000D);
        assert_eq!(VBE_OP_CURSOR_SET_IMAGE, 0x000E);
        assert_eq!(VBE_OP_CURSOR_SET_COLORS, 0x000F);
        assert_eq!(VBE_OP_CURSOR_MOVE, 0x0010);
        assert_eq!(VBE_OP_CURSOR_SHOW, 0x0011);
        assert_eq!(VBE_OP_CURSOR_HIDE, 0x0012);
        assert_eq!(VBE_OP_CURSOR_RELEASE, 0x0013);
        assert_eq!(VBE_CAP_HW_CURSOR, 1 << 9);
        assert_eq!(VBE_CURSOR_IMAGE_BYTES, 1024);
        assert_eq!(size_of::<VbeCursorAcquireReq>(), 12);
        assert_eq!(size_of::<VbeCursorSetImageReq>(), 4);
        assert_eq!(size_of::<VbeCursorColorsReq>(), 12);
        assert_eq!(size_of::<VbeCursorMoveReq>(), 12);
    }

    #[test]
    fn surface_abi_constants_and_layouts() {
        assert_eq!(VBE_OP_CREATE_SURFACE, 0x0008);
        assert_eq!(VBE_OP_DESTROY_SURFACE, 0x0009);
        assert_eq!(VBE_OP_BLIT_SURFACE, 0x000A);
        assert_eq!(VBE_OP_UPLOAD_SURFACE, 0x000B);
        assert_eq!(VBE_OP_CONFIGURE_ARENA, 0x000C);
        assert_eq!(VBE_ERR_STALE_HANDLE, 9);
        assert_eq!(VBE_ERR_NO_SURFACE_SPACE, 10);
        assert_eq!(VBE_CAP_SURFACES, 1 << 8);
        assert_eq!(size_of::<VbeCreateSurfaceReq>(), 16);
        assert_eq!(size_of::<VbeDestroySurfaceReq>(), 8);
        assert_eq!(size_of::<VbeBlitSurfaceReq>(), 24);
        assert_eq!(size_of::<VbeUploadSurfaceReq>(), 24);
        assert_eq!(size_of::<VbeConfigureArenaReq>(), 12);
    }

    #[test]
    fn upload_surface_validation_uses_the_upload_rules() {
        // A 32x16 surface at 2 bytes per pixel: the same acceptance
        // rules as op 7, bounded by the surface instead of the mode.
        let req = VbeUploadSurfaceReq {
            handle: 0x0101,
            x: 16, y: 8, w: 16, h: 8,
            payload_bytes: 256, reserved: 0,
        };
        assert_eq!(req.validate(32, 16, 2), Ok(32));
        for bad in [
            VbeUploadSurfaceReq { x: 17, ..req },        // past surface width
            VbeUploadSurfaceReq { y: 9, ..req },         // past surface height
            VbeUploadSurfaceReq { reserved: 1, ..req },  // reserved must be zero
            VbeUploadSurfaceReq { payload_bytes: 255, ..req },
            VbeUploadSurfaceReq { w: 0, ..req },
        ] {
            assert_eq!(bad.validate(32, 16, 2), Err(VBE_ERR_INVALID_RECT));
        }
        // In-bounds but over the shared payload cap: 128x128x4.
        let big = VbeUploadSurfaceReq {
            handle: 1, x: 0, y: 0, w: 128, h: 128,
            payload_bytes: 128 * 128 * 4, reserved: 0,
        };
        assert_eq!(big.validate(128, 128, 4), Err(VBE_ERR_INVALID_RECT));
        // The blit half converts losslessly to an ordinary BitBlt.
        let blit = VbeBlitSurfaceReq {
            handle: 7, src_x: 1, src_y: 2, dst_x: 3, dst_y: 4,
            w: 5, h: 6, rop: VBE_ROP_SRCCOPY,
        };
        assert_eq!(
            blit.to_blit_req(),
            VbeBlitReq { src_x: 1, src_y: 2, dst_x: 3, dst_y: 4, w: 5, h: 6, rop: VBE_ROP_SRCCOPY }
        );
    }

    #[test]
    fn vbe_mode_desc_validation() {
        let good = sample_mode_640x480x32();
        assert_eq!(good.bytes_per_pixel(), Some(4));
        assert_eq!(good.validate(), Ok(()));

        let bad_bpp = VbeModeDesc { bpp: 12, ..good };
        assert_eq!(bad_bpp.validate(), Err(VBE_ERR_INVALID_MODE));

        let rgb555 = VbeModeDesc { bpp: 15, pitch: 1280, lfb_size: 1280 * 480, red_shift: 10, green_shift: 5, blue_shift: 0, ..good };
        assert_eq!(rgb555.bytes_per_pixel(), Some(2));
        assert_eq!(rgb555.validate(), Ok(()));
        assert_eq!(VbeModeDesc { pitch: 1279, ..rgb555 }.validate(), Err(VBE_ERR_INVALID_MODE));

        let bad_pitch = VbeModeDesc {
            pitch: 640 * 4 - 4,
            ..good
        };
        assert_eq!(bad_pitch.validate(), Err(VBE_ERR_INVALID_MODE));

        let unaligned_lfb = VbeModeDesc {
            lfb_phys: 0xE000_0004,
            ..good
        };
        assert_eq!(unaligned_lfb.validate(), Err(VBE_ERR_INVALID_MODE));

        let too_small = VbeModeDesc {
            lfb_size: 4096,
            ..good
        };
        assert_eq!(too_small.validate(), Err(VBE_ERR_INVALID_MODE));

        let low_phys = VbeModeDesc {
            lfb_phys: 0x000A_0000,
            ..good
        };
        assert_eq!(low_phys.validate(), Err(VBE_ERR_INVALID_MODE));

        let rounded_wrap = VbeModeDesc {
            width: 1,
            height: 1,
            pitch: 4,
            lfb_phys: 0xFFFF_F000,
            lfb_size: 4,
            ..good
        };
        assert_eq!(rounded_wrap.validate(), Err(VBE_ERR_INVALID_MODE));

        let wrap_phys = VbeModeDesc {
            lfb_phys: 0xFFFF_F000,
            ..good
        };
        assert_eq!(wrap_phys.validate(), Err(VBE_ERR_INVALID_MODE));
    }

    #[test]
    fn upload_validation_rejects_bad_payload_and_bounds() {
        let mode = sample_mode_640x480x32();
        let req = VbeUploadReq { x: 624, y: 464, w: 16, h: 16, payload_bytes: 1024, reserved: 0 };
        assert_eq!(req.validate(&mode), Ok(64));
        for bad in [
            VbeUploadReq { x: 625, ..req },
            VbeUploadReq { y: 465, ..req },
            VbeUploadReq { reserved: 1, ..req },
            VbeUploadReq { payload_bytes: 1023, ..req },
            VbeUploadReq { w: 0, ..req },
            VbeUploadReq { x: 0, y: 0, w: 64, h: 32, payload_bytes: 8192, ..req },
        ] {
            assert_eq!(bad.validate(&mode), Err(VBE_ERR_INVALID_RECT));
        }
    }

    #[test]
    fn vbe_fill_and_blit_bounds_validation() {
        let mode = sample_mode_640x480x32();
        let ok_fill = VbeFillReq {
            x: 600,
            y: 440,
            w: 40,
            h: 40,
            color: 0x00FF_00FF,
            rop: VBE_ROP_PATCOPY,
        };
        assert_eq!(ok_fill.validate_bounds(&mode), Ok(()));

        let oob_fill = VbeFillReq { w: 41, ..ok_fill };
        assert_eq!(oob_fill.validate_bounds(&mode), Err(VBE_ERR_INVALID_RECT));

        let ok_blit = VbeBlitReq {
            src_x: 10,
            src_y: 20,
            dst_x: 600,
            dst_y: 440,
            w: 40,
            h: 40,
            rop: VBE_ROP_SRCCOPY,
        };
        assert_eq!(ok_blit.validate_bounds(&mode), Ok(()));

        let oob_blit = VbeBlitReq { dst_y: 441, ..ok_blit };
        assert_eq!(oob_blit.validate_bounds(&mode), Err(VBE_ERR_INVALID_RECT));
    }
}
