//! Trident CyberBlade XP-Ai1 (`1023:8820`, rev `0x82`) BladeXP 2D Graphics Engine (GE).
//!
//! Register offsets and sequences verified from Linux `drivers/video/fbdev/tridentfb.c`
//! (`is_xp()`, `xp_init_accel()`, `xp_fill_rect()`, `xp_copy_rect()`, `xp_wait_engine()`)
//! and X.Org `xf86-video-trident` (`xp_accel.c`, `trident_regs.h`, `trident_driver.c`).
//! See `docs/stage-g/TRIDENT-8820-REGS.md`.

use abi::vbe_abi::{
    VBE_ERR_HW_TIMEOUT, VBE_ERR_INVALID_MODE, VBE_ERR_INVALID_RECT, VBE_ERR_UNSUPPORTED,
    VBE_PF_TRANSPARENT_BG, VbeBlitReq, VbeFillReq, VbeModeDesc, VbePatternFillReq,
};

use crate::sw_2d::{rop3_effective, rop3_fill_reduced};

/// Trident Microsystems PCI Vendor ID.
pub const TRIDENT_PCI_VENDOR: u16 = 0x1023;

/// Trident CyberBlade XP-Ai1 PCI Device ID (`CYBERBLADEXPAi1`, rev `0x82`).
pub const TRIDENT_PCI_DEVICE_XP_AI1: u16 = 0x8820;

/// Number of 4 KiB pages to map for Trident PCI BAR1 MMIO (`0x20000` = 128 KiB).
pub const TRIDENT_MMIO_PAGES: u32 = 32;

// Verified BladeXP (`xp_*`) MMIO register offsets relative to PCI BAR1:
pub const XP_REG_STATUS: u32 = 0x2120; // 8-bit: bit 7 (0x80) = GE busy; write 0x00 to reset
pub const XP_REG_COMMAND: u32 = 0x2124; // 8-bit: write 0x01 (GE_BLT) to trigger
pub const XP_REG_OPER: u32 = 0x2125; // 8-bit: depth | stride_hint | 0x40 (0x40 must be present in the register for downward copies to execute; set at configure and re-programmed by every op)
pub const XP_REG_CLIP_CTL: u32 = 0x2126; // 8-bit: write 0x03 on init
pub const XP_REG_ROP: u32 = 0x2127; // 8-bit: Windows ROP3 (0xF0 = PATCOPY, 0xCC = SRCCOPY)
pub const XP_REG_DRAW_MODE: u32 = 0x2128; // 32-bit: 0x4000 SOLIDFILL, 0x0004 SCR2SCR (+ XNEG/YNEG)
pub const XP_REG_DST_XY: u32 = 0x2138; // 32-bit: OLDDST = (x << 16) | y
pub const XP_REG_SRC_XY: u32 = 0x213C; // 32-bit: OLDSRC = (sx << 16) | sy
pub const XP_REG_DIM_WH: u32 = 0x2140; // 32-bit: OLDDIM = (w << 16) | h (exact w/h, NOT w-1/h-1)
pub const XP_REG_SRC_OFFSET: u32 = 0x2150; // 32-bit: pitch_px << shift
pub const XP_REG_DST_OFFSET: u32 = 0x2154; // 32-bit: pitch_px << shift
pub const XP_REG_FG_COLOR: u32 = 0x2158; // 32-bit: replicated foreground color
pub const XP_REG_BG_COLOR: u32 = 0x215C; // 32-bit: replicated background color (mono pattern expansion)
// Mono pattern registers (xf86-video-trident's pattern writes in
// its mono pattern fill path): the two dwords carry the 8x8
// pattern exactly as the ABI lays it out — rows 0..=3 in the low
// register, rows 4..=7 in the high one, one byte per row, lowest
// byte first — so the request fields transcribe verbatim.
pub const XP_REG_PATTERN_LO: u32 = 0x2180; // 32-bit: pattern rows 0..=3
pub const XP_REG_PATTERN_HI: u32 = 0x2184; // 32-bit: pattern rows 4..=7

// BAR1 MMIO-mirrored VGA CRTC index/data register offsets. The
// mirror exists at these offsets but must not be used for CRTC
// access: silicon proved its reads broken (index reads return FF,
// data reads do not return the stored register — PLAN.md
// Phase 3), so every CRTC access in this driver goes through the
// legacy I/O ports at the same numbers instead (see `release_hw`
// and the cursor register layer). The constants stay as the
// record of where the mirror sits and why it is not used.
pub const XP_MMIO_CRTC_IDX: u32 = 0x03D4;
pub const XP_MMIO_CRTC_DATA: u32 = 0x03D5;

// Verified BladeXP command/flag constants:
pub const XP_STATUS_BUSY: u8 = 0x80;
pub const XP_CMD_GE_BLT: u8 = 0x01;
pub const XP_ROP_PATCOPY: u8 = 0xF0;
pub const XP_ROP_SRCCOPY: u8 = 0xCC;
pub const XP_MODE_SOLIDFILL: u32 = 0x0000_4000;
pub const XP_MODE_SCR2SCR: u32 = 0x0000_0004;
pub const XP_DIR_YNEG: u32 = 0x0000_0100;
pub const XP_DIR_XNEG: u32 = 0x0000_0200;
pub const XP_MODE_PATMONO: u32 = 0x0000_0020; // DRAW_MODE: source is a monochrome pattern (PATMONO in both reference drivers' DRAWFLAG tables)
pub const XP_DRAW_TRANSPARENT: u32 = 0x0000_1000; // DRAW_MODE: mono transparency — pattern 0 bits leave the destination untouched (the DRAWFLAG transparency bit; X.Org sets it when a mono fill has no background colour)
pub const XP_DRAW_PATTERN_XAA_BITS: u32 = 0x001C_0000; // DRAW_MODE bits 18-20: set verbatim by the X.Org BladeXP mono pattern setup (drawflag |= 7<<18) and by no other op in that driver; the register header names no function for them. Carried exactly as the proven driver writes them — the first silicon pattern leg ran without them (and without dropping SOLIDFILL) and rendered a systematically distorted pattern that no pattern-upload permutation could explain.

/// Bounded idle poll iterations before resetting GE and returning timeout.
pub const XP_IDLE_TIMEOUT_ITERS: u32 = 1_000_000;

/// PCI discovery result for a Trident CyberBlade XP-Ai1 controller.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TridentPciInfo {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor: u16,
    pub device: u16,
    pub rev: u8,
    pub lfb_bar0_phys: u32,
    pub mmio_bar1_phys: u32,
}

/// Abstract MMIO register bus so BladeXP 2D GE sequences are 100% unit-testable on host.
pub trait MmioBus {
    fn read8(&self, offset: u32) -> u8;
    fn write8(&mut self, offset: u32, val: u8);
    fn read32(&self, offset: u32) -> u32;
    fn write32(&mut self, offset: u32, val: u32);
}

/// Abstract VGA Port I/O bus for enabling Trident GE + MMIO prior to MMIO access.
pub trait VgaPio {
    fn inb(&self, port: u16) -> u8;
    fn outb(&mut self, port: u16, val: u8);
}

/// Live Ring-0 MMIO bus backed by a JEMM-mapped flat linear base address.
pub struct LiveMmioBus {
    base: u32,
}

impl LiveMmioBus {
    #[inline]
    pub const fn new(base: u32) -> Self {
        Self { base }
    }
}

impl MmioBus for LiveMmioBus {
    #[inline]
    fn read8(&self, offset: u32) -> u8 {
        let addr = self.base.wrapping_add(offset) as *const u8;
        unsafe { core::ptr::read_volatile(addr) }
    }

    #[inline]
    fn write8(&mut self, offset: u32, val: u8) {
        let addr = self.base.wrapping_add(offset) as *mut u8;
        unsafe { core::ptr::write_volatile(addr, val) }
    }

    #[inline]
    fn read32(&self, offset: u32) -> u32 {
        let addr = self.base.wrapping_add(offset) as *const u32;
        unsafe { core::ptr::read_volatile(addr) }
    }

    #[inline]
    fn write32(&mut self, offset: u32, val: u32) {
        let addr = self.base.wrapping_add(offset) as *mut u32;
        unsafe { core::ptr::write_volatile(addr, val) }
    }
}

/// Common 2D accelerator trait implemented by hardware backends.
pub trait Accel2d {
    fn is_hw_ready(&self) -> bool;
    fn configure_mode<B: MmioBus, P: VgaPio>(
        &mut self,
        bus: &mut B,
        pio: &mut P,
        mode: &VbeModeDesc,
    ) -> Result<(), u32>;
    fn fill_rect<B: MmioBus>(
        &mut self,
        bus: &mut B,
        mode: &VbeModeDesc,
        req: &VbeFillReq,
    ) -> Result<(), u32>;
    fn bit_blt<B: MmioBus>(
        &mut self,
        bus: &mut B,
        mode: &VbeModeDesc,
        req: &VbeBlitReq,
    ) -> Result<(), u32>;
    fn pattern_fill<B: MmioBus>(
        &mut self,
        bus: &mut B,
        mode: &VbeModeDesc,
        req: &VbePatternFillReq,
    ) -> Result<(), u32>;
    fn sync<B: MmioBus>(&mut self, bus: &mut B) -> Result<(), u32>;
    fn release_hw<B: MmioBus, P: VgaPio>(&mut self, bus: &mut B, pio: &mut P) -> Result<(), u32>;
}

/// Trident CyberBlade XP-Ai1 (`1023:8820`) BladeXP 2D GE driver state.
#[derive(Copy, Clone, Debug)]
pub struct Trident2dEngine {
    pub hw_ready: bool,
    pub mmio_enabled: bool,
    pub eng_oper: u8,
    pub active_bpp: u8,
    pub active_pitch: u32,
}

impl Trident2dEngine {
    pub const fn new() -> Self {
        Self {
            hw_ready: false,
            mmio_enabled: false,
            eng_oper: 0,
            active_bpp: 0,
            active_pitch: 0,
        }
    }

    /// Experimental cached image presentation. Caller must establish a
    /// verified, exclusively mapped offscreen range and same native format.
    /// No current JLM opcode invokes this before silicon qualification.
    pub fn blit_cached<B: MmioBus>(&mut self,bus:&mut B,mode:&VbeModeDesc,
        arena:&crate::vram_arena::VramArena,handle:crate::vram_arena::SurfaceHandle,
        req:&VbeBlitReq)->Result<(),u32>{
        if !self.hw_ready || self.active_pitch!=mode.pitch || self.active_bpp!=mode.bpp {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        let (virtual_mode,translated)=arena.gpu_blit_plan(handle,mode,req)?;
        self.bit_blt(bus,&virtual_mode,&translated)
    }

    /// Replicate packed color across 32 bits for BladeXP `XP_REG_FG_COLOR (0x2158)`.
    #[inline]
    pub const fn replicate_color(color: u32, bpp: u8) -> u32 {
        match bpp {
            8 => {
                let c = color & 0xFF;
                c | (c << 8) | (c << 16) | (c << 24)
            }
            16 => {
                let c = color & 0xFFFF;
                c | (c << 16)
            }
            _ => color,
        }
    }

    /// Compute `(depth, shift, oper)` for `xp_init_accel(pitch_px, bpp)`.
    #[inline]
    pub const fn compute_mode_params(mode: &VbeModeDesc) -> Option<(u8, u32, u8, u32)> {
        let (depth, shift, bytes_pp) = match mode.bpp {
            8 => (0u8, 18u32, 1u32),
            16 => (1u8, 19u32, 2u32),
            32 => (2u8, 20u32, 4u32),
            24 => (3u8, 20u32, 3u32),
            _ => return None,
        };
        if mode.pitch % bytes_pp != 0 {
            return None;
        }
        let pitch_px = mode.pitch / bytes_pp;
        let stride_hint: u8 = match mode.pitch {
            512 | 8192 => 0x00,
            1024 => 0x04,
            2048 => 0x08,
            4096 => 0x0C,
            _ => 0x00,
        };
        let oper = depth | stride_hint;
        // The offset registers hold pitch_px shifted into the top of a
        // 32-bit field, so a pitch_px with bits at or above the shift
        // would wrap and silently program a wrong (often zero) stride
        // while the engine reports ready. Reject those modes instead:
        // the caller degrades them to the software engine, which has
        // no such encoding limit.
        if pitch_px >= (1u32 << (32 - shift)) {
            return None;
        }
        let v1 = pitch_px << shift;
        Some((depth, shift, oper, v1))
    }

    /// Enable Trident New Mode, Graphics Engine (`3D4:36 |= 0x80`), and MMIO (`3D4:39 |= 0x01`)
    /// via VGA PIO before accessing BAR1 MMIO registers.
    pub fn enable_ge_and_mmio<P: VgaPio>(&mut self, pio: &mut P) {
        if self.mmio_enabled {
            return;
        }
        // 1. Enter New Mode: outb(0x3C4, 0x0B); inb(0x3C5)
        pio.outb(0x3C4, 0x0B);
        let _ = pio.inb(0x3C5);
        // 2. Unlock Protection (3C4:11 <- 0x92) and NewMode1 (3C4:0E <- 0x80)
        pio.outb(0x3C4, 0x11);
        pio.outb(0x3C5, 0x92);
        pio.outb(0x3C4, 0x0E);
        pio.outb(0x3C5, 0x80);
        // 3. Enable Graphics Engine (3D4:36 |= 0x80)
        pio.outb(0x3D4, 0x36);
        let ge = pio.inb(0x3D5);
        pio.outb(0x3D5, ge | 0x80);
        // 4. Enable MMIO (3D4:39 |= 0x01) — NOTE: VGA PIO is blocked while bit 0 is set!
        pio.outb(0x3D4, 0x39);
        let pci_reg = pio.inb(0x3D5);
        pio.outb(0x3D5, pci_reg | 0x01);
        self.mmio_enabled = true;
    }

    /// Wait for BladeXP GE idle (`(read8(0x2120) & 0x80) == 0`); reset GE on timeout.
    ///
    /// Takes `&mut self` because a timeout changes the engine's truth:
    /// the timeout path resets the GE, so the configured mode can no
    /// longer be trusted and `hw_ready` is cleared. Callers must
    /// reconfigure rather than keep issuing operations against an
    /// engine whose state was just reset under them.
    pub fn wait_idle<B: MmioBus>(&mut self, bus: &mut B) -> Result<(), u32> {
        let mut spins = 0u32;
        while (bus.read8(XP_REG_STATUS) & XP_STATUS_BUSY) != 0 {
            spins += 1;
            if spins >= XP_IDLE_TIMEOUT_ITERS {
                bus.write8(XP_REG_STATUS, 0x00);
                self.hw_ready = false;
                return Err(VBE_ERR_HW_TIMEOUT);
            }
        }
        Ok(())
    }

    /// Reprogram the GE stride for an adopted scanline pitch
    /// (op 0x16), without a full mode reconfigure: OPER and both
    /// offset registers take the new pitch's encoding, exactly as
    /// `configure_mode` programs them, so the engine's stride can
    /// never drift from the mode's. A pitch the GE cannot encode
    /// degrades the engine to software (`hw_ready` cleared) rather
    /// than failing the caller — the disposition SetLfb gives
    /// modes the GE cannot encode — because the adoption is a
    /// CRTC fact the drawing paths must honour either way.
    /// Callers sync the engine first: rewriting the stride under
    /// an in-flight operation would corrupt it.
    pub fn reprogram_pitch<B: MmioBus>(&mut self, bus: &mut B, mode: &VbeModeDesc) {
        if !self.hw_ready {
            return;
        }
        match Self::compute_mode_params(mode) {
            Some((_depth, _shift, oper, v1)) => {
                self.eng_oper = oper | 0x40;
                bus.write8(XP_REG_OPER, self.eng_oper);
                bus.write32(XP_REG_DST_OFFSET, v1);
                bus.write32(XP_REG_SRC_OFFSET, v1);
                self.active_bpp = mode.bpp;
                self.active_pitch = mode.pitch;
            }
            None => {
                self.hw_ready = false;
            }
        }
    }

    /// The pattern dwords as the GE receives them: verbatim,
    /// the ABI's two dwords exactly as the request carries
    /// them — the same values the X.Org BladeXP setup writes
    /// to 0x2180/0x2184 from XAA's packed pattern. An earlier
    /// build uploaded the rows permuted ([0,7,6,5,4,3,2,1],
    /// cancelling a bottom-up row consumption derived from
    /// one leg's mismatch count); the re-run produced the
    /// identical count (53) plus 60 on an asymmetric second
    /// pattern, refuting the row-order theory — the defect
    /// was in DRAW_MODE, not the upload (see `pattern_fill`).
    fn pattern_upload_dwords(req: &VbePatternFillReq) -> (u32, u32) {
        (req.pattern_lo, req.pattern_hi)
    }
}

impl Accel2d for Trident2dEngine {
    #[inline]
    fn is_hw_ready(&self) -> bool {
        self.hw_ready
    }

    fn configure_mode<B: MmioBus, P: VgaPio>(
        &mut self,
        bus: &mut B,
        pio: &mut P,
        mode: &VbeModeDesc,
    ) -> Result<(), u32> {
        let Some((_depth, _shift, oper, v1)) = Self::compute_mode_params(mode) else {
            self.hw_ready = false;
            return Err(VBE_ERR_INVALID_MODE);
        };

        self.hw_ready = false;
        self.enable_ge_and_mmio(pio);
        self.wait_idle(bus)?;

        // Program OPER with the 0x40 bit already set, not just in
        // `eng_oper`: the GE only executes a downward screen-to-screen
        // copy correctly while OPER carries that bit, and a blit issued
        // before the session's first fill would otherwise run against
        // a register that never received it (proven on silicon: such
        // blits leave the destination untouched and damage rows below
        // the rectangle). The register must hold the post-fill value
        // from configuration time on.
        self.eng_oper = oper | 0x40;
        bus.write8(XP_REG_OPER, self.eng_oper);
        bus.write32(XP_REG_DST_OFFSET, v1);
        bus.write32(XP_REG_SRC_OFFSET, v1);
        bus.write8(XP_REG_CLIP_CTL, 0x03);

        self.active_bpp = mode.bpp;
        self.active_pitch = mode.pitch;
        self.hw_ready = true;
        Ok(())
    }

    fn fill_rect<B: MmioBus>(
        &mut self,
        bus: &mut B,
        mode: &VbeModeDesc,
        req: &VbeFillReq,
    ) -> Result<(), u32> {
        if !self.hw_ready {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        // The GE is programmed with the byte reduced under
        // the ABI's fill convention (S := P, see
        // `rop3_fill_reduced`): a solid fill whose byte
        // depends on S never retires on this chip, because
        // SOLIDFILL has no framebuffer source to feed it.
        // The reduced byte computes the identical function
        // and never varies with S. A field that is not a byte
        // at all is still refused (the software engine
        // resolves the field through the same helper, so the
        // two engines can never disagree about which fields
        // are legal).
        let Some(rop) = rop3_effective(req.rop, XP_ROP_PATCOPY) else {
            return Err(VBE_ERR_UNSUPPORTED);
        };
        let rop = rop3_fill_reduced(rop);
        req.validate_bounds(mode)?;
        if req.w == 0 || req.h == 0 {
            return Ok(());
        }

        self.wait_idle(bus)?;
        let color = Self::replicate_color(req.color, mode.bpp);
        let dim = ((req.w as u32) << 16) | (req.h as u32);
        let dst = ((req.x as u32) << 16) | (req.y as u32);

        bus.write8(XP_REG_ROP, rop);
        bus.write32(XP_REG_FG_COLOR, color);
        bus.write32(XP_REG_DRAW_MODE, XP_MODE_SOLIDFILL);
        bus.write32(XP_REG_DIM_WH, dim);
        bus.write32(XP_REG_DST_XY, dst);
        bus.write8(XP_REG_COMMAND, XP_CMD_GE_BLT);
        bus.write8(XP_REG_OPER, self.eng_oper);
        Ok(())
    }

    fn bit_blt<B: MmioBus>(
        &mut self,
        bus: &mut B,
        mode: &VbeModeDesc,
        req: &VbeBlitReq,
    ) -> Result<(), u32> {
        if !self.hw_ready {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        let Some(rop) = rop3_effective(req.rop, XP_ROP_SRCCOPY) else {
            return Err(VBE_ERR_UNSUPPORTED);
        };
        req.validate_bounds(mode)?;
        if req.w == 0 || req.h == 0 {
            return Ok(());
        }
        // A self-copy is a no-op only under SRCCOPY, the one byte
        // whose truth table says so; under any other byte the
        // operation executes, as the software engine's does.
        if rop == XP_ROP_SRCCOPY && req.src_x == req.dst_x && req.src_y == req.dst_y {
            return Ok(());
        }

        let mut dir = XP_MODE_SCR2SCR;
        let mut sx = req.src_x as u32;
        let mut sy = req.src_y as u32;
        let mut dx = req.dst_x as u32;
        let mut dy = req.dst_y as u32;

        if sx < dx && sy == dy {
            dir |= XP_DIR_XNEG;
            sx = sx.checked_add((req.w - 1) as u32).ok_or(VBE_ERR_INVALID_RECT)?;
            dx = dx.checked_add((req.w - 1) as u32).ok_or(VBE_ERR_INVALID_RECT)?;
        }
        if sy < dy {
            dir |= XP_DIR_YNEG;
            sy = sy.checked_add((req.h - 1) as u32).ok_or(VBE_ERR_INVALID_RECT)?;
            dy = dy.checked_add((req.h - 1) as u32).ok_or(VBE_ERR_INVALID_RECT)?;
        }

        self.wait_idle(bus)?;
        bus.write32(XP_REG_DRAW_MODE, dir);
        bus.write8(XP_REG_ROP, rop);
        // The ABI defines the blit's pattern operand as all-ones
        // (the ABI has no brush state). If the GE takes a pattern
        // input for a ternary ROP in screen-to-screen mode, the
        // foreground register is where a pattern would live, so
        // it is programmed to all-ones: the hardware then sees
        // exactly the operand the software engine computes with.
        bus.write32(XP_REG_FG_COLOR, 0xFFFF_FFFF);
        bus.write32(XP_REG_SRC_XY, (sx << 16) | sy);
        bus.write32(XP_REG_DST_XY, (dx << 16) | dy);
        bus.write32(XP_REG_DIM_WH, ((req.w as u32) << 16) | (req.h as u32));
        // Program OPER before triggering: that state is the blit's own
        // responsibility, not something a previous fill may happen to
        // have left behind. Without the 0x40 bit in the register, a
        // downward copy degenerates on the hardware (destination left
        // untouched, rows below the rectangle damaged), so a blit must
        // never depend on session history for it.
        bus.write8(XP_REG_OPER, self.eng_oper);
        bus.write8(XP_REG_COMMAND, XP_CMD_GE_BLT);
        Ok(())
    }

    /// Monochrome 8x8 pattern fill, the X.Org-proven BladeXP
    /// form: the pattern dwords go to 0x2180/0x2184, FG/BG
    /// carry the replicated expansion colours, and DRAW_MODE
    /// is PATMONO plus the bits the X.Org BladeXP setup sets
    /// for this op and no other (18-20, `XP_DRAW_PATTERN_XAA_
    /// BITS`) — notably WITHOUT SOLIDFILL, which that setup
    /// also omits — plus the transparency bit when the request
    /// asks for a transparent background. The ROP is PATCOPY:
    /// the expansion is the whole operation, there is no
    /// destination term to combine. The sequence mirrors
    /// `fill_rect` (same state family, OPER after COMMAND) so
    /// the two ops can never drift in their engine discipline.
    ///
    /// The dwords are the ABI dwords verbatim. The first
    /// silicon leg (VBEACCQ, 2026-12-01) rendered a distorted
    /// pattern (53 of 273 pixels wrong on the leg's diagonal,
    /// same count opaque and transparent) under a DRAW_MODE
    /// of SOLIDFILL|PATMONO; a row-permutation theory fit
    /// that count but its cancelling upload changed nothing
    /// on the re-run (53 again, 60 on an asymmetric second
    /// pattern), so the permutation was reverted and the
    /// DRAW_MODE brought to the proven driver's exact form.
    /// The leg's bitmap-dump cases are the proof either way.
    fn pattern_fill<B: MmioBus>(
        &mut self,
        bus: &mut B,
        mode: &VbeModeDesc,
        req: &VbePatternFillReq,
    ) -> Result<(), u32> {
        if !self.hw_ready {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        if req.flags & !VBE_PF_TRANSPARENT_BG != 0 {
            return Err(VBE_ERR_INVALID_RECT);
        }
        req.validate_bounds(mode)?;
        if req.w == 0 || req.h == 0 {
            return Ok(());
        }

        self.wait_idle(bus)?;
        let fg = Self::replicate_color(req.fg, mode.bpp);
        let bg = Self::replicate_color(req.bg, mode.bpp);
        let mut draw = XP_MODE_PATMONO | XP_DRAW_PATTERN_XAA_BITS;
        if req.flags & VBE_PF_TRANSPARENT_BG != 0 {
            draw |= XP_DRAW_TRANSPARENT;
        }
        let dim = ((req.w as u32) << 16) | (req.h as u32);
        let dst = ((req.x as u32) << 16) | (req.y as u32);

        let (pat_lo, pat_hi) = Self::pattern_upload_dwords(req);
        bus.write32(XP_REG_PATTERN_LO, pat_lo);
        bus.write32(XP_REG_PATTERN_HI, pat_hi);
        bus.write32(XP_REG_FG_COLOR, fg);
        bus.write32(XP_REG_BG_COLOR, bg);
        bus.write8(XP_REG_ROP, XP_ROP_PATCOPY);
        bus.write32(XP_REG_DRAW_MODE, draw);
        bus.write32(XP_REG_DIM_WH, dim);
        bus.write32(XP_REG_DST_XY, dst);
        bus.write8(XP_REG_COMMAND, XP_CMD_GE_BLT);
        bus.write8(XP_REG_OPER, self.eng_oper);
        Ok(())
    }

    fn sync<B: MmioBus>(&mut self, bus: &mut B) -> Result<(), u32> {
        if !self.hw_ready {
            return Ok(());
        }
        self.wait_idle(bus)
    }

    /// Sync GE and clear `PCIReg` bit 0 (`0x3D4:0x39 &= ~0x01`) so subsequent
    /// VGA PIO / BIOS `INT 10h` calls work cleanly.
    ///
    /// The read-modify-write goes through the legacy CRTC ports,
    /// not the BAR1 MMIO mirror: silicon proved the mirror cannot
    /// read these registers back (VCURP2.LOG — 0x39 holds 0x04
    /// through the ports while the mirror reads FF), so a mirrored
    /// RMW would compute its write-back from FF and destroy every
    /// other bit in the register (0xFE where 0x04 belongs). The
    /// ports return the stored value, so the clear preserves the
    /// rest of the register — the same reason the cursor register
    /// layer uses them. The index port is written, never read: the
    /// register wanted is always known.
    fn release_hw<B: MmioBus, P: VgaPio>(&mut self, bus: &mut B, pio: &mut P) -> Result<(), u32> {
        if !self.mmio_enabled {
            self.hw_ready = false;
            return Ok(());
        }
        // Keep MMIO ownership on timeout so release can be retried safely.
        self.wait_idle(bus)?;
        pio.outb(0x3D4, 0x39);
        let pci_reg = pio.inb(0x3D5);
        pio.outb(0x3D5, pci_reg & !0x01);
        self.mmio_enabled = false;
        self.hw_ready = false;
        Ok(())
    }
}

/// Scan PCI buses 0 and 1 (AGP) using a caller-supplied config-read closure.
///
/// Any `1023:8820` revision is accepted deliberately: the verified
/// reference unit is rev `0x82`, but the reference drivers key their
/// BladeXP sequences off the device ID alone and nothing in the
/// register programming is revision-sensitive, so gating on one
/// revision would refuse working hardware for no proven reason.
/// The found revision is still reported in caps for diagnostics.
pub fn probe_trident_pci_with<F>(mut read32: F) -> Option<TridentPciInfo>
where
    F: FnMut(u8, u8, u8, u8) -> u32,
{
    for bus in 0u8..=1 {
        for dev in 0u8..32 {
            let id = read32(bus, dev, 0, 0x00);
            let vendor = (id & 0xFFFF) as u16;
            let device = (id >> 16) as u16;
            if vendor != TRIDENT_PCI_VENDOR || device != TRIDENT_PCI_DEVICE_XP_AI1 {
                continue;
            }
            let class_rev = read32(bus, dev, 0, 0x08);
            let rev = (class_rev & 0xFF) as u8;
            let bar0 = read32(bus, dev, 0, 0x10);
            let bar1 = read32(bus, dev, 0, 0x14);
            // BAR0 (& 0xFFFFFFF0) = LFB; BAR1 (& 0xFFFFC000) = MMIO aperture.
            let lfb_bar0_phys = if (bar0 & 1) == 0 {
                bar0 & 0xFFFF_FFF0
            } else {
                0
            };
            let mmio_bar1_phys = if (bar1 & 1) == 0 {
                bar1 & 0xFFFF_C000
            } else {
                0
            };
            return Some(TridentPciInfo {
                bus,
                dev,
                func: 0,
                vendor,
                device,
                rev,
                lfb_bar0_phys,
                mmio_bar1_phys,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use abi::vbe_abi::{VBE_ROP_PATCOPY, VBE_ROP_SRCCOPY};
    use crate::trident_cursor::test_support::SiliconPio;

    #[derive(Default)]
    struct MockBus {
        writes: Vec<(u32, u32, u8)>, // (offset, value, width_bytes)
        status: u8,
    }

    impl MmioBus for MockBus {
        fn read8(&self, offset: u32) -> u8 {
            match offset {
                XP_REG_STATUS => self.status,
                _ => 0,
            }
        }
        fn write8(&mut self, offset: u32, val: u8) {
            self.writes.push((offset, val as u32, 1));
        }
        fn read32(&self, _offset: u32) -> u32 {
            0
        }
        fn write32(&mut self, offset: u32, val: u32) {
            self.writes.push((offset, val, 4));
        }
    }

    #[derive(Default)]
    struct MockPio {
        ops: Vec<(bool, u16, u8)>, // (is_write, port, val)
    }

    impl VgaPio for MockPio {
        fn inb(&self, _port: u16) -> u8 {
            0x00
        }
        fn outb(&mut self, port: u16, val: u8) {
            self.ops.push((true, port, val));
        }
    }

    fn mode_1024x768x16() -> VbeModeDesc {
        VbeModeDesc {
            width: 1024,
            height: 768,
            pitch: 2048,
            bpp: 16,
            red_shift: 11,
            green_shift: 5,
            blue_shift: 0,
            lfb_phys: 0xFC00_0000,
            lfb_size: 1024 * 768 * 2,
            mode_num: 0x4117,
            reserved: 0,
        }
    }

    #[test]
    fn pci_probe_finds_trident_8820_on_agp_bus1() {
        let info = probe_trident_pci_with(|bus, dev, _func, off| {
            if bus == 1 && dev == 0 {
                match off {
                    0x00 => {
                        ((TRIDENT_PCI_DEVICE_XP_AI1 as u32) << 16) | (TRIDENT_PCI_VENDOR as u32)
                    }
                    0x08 => 0x0300_0082,
                    0x10 => 0xFC00_0008,
                    0x14 => 0xE400_0000,
                    _ => 0,
                }
            } else {
                0xFFFF_FFFF
            }
        })
        .expect("should detect Trident 1023:8820 on bus 1");

        assert_eq!(info.bus, 1);
        assert_eq!(info.dev, 0);
        assert_eq!(info.vendor, 0x1023);
        assert_eq!(info.device, 0x8820);
        assert_eq!(info.rev, 0x82);
        assert_eq!(info.lfb_bar0_phys, 0xFC00_0000);
        assert_eq!(info.mmio_bar1_phys, 0xE400_0000);
    }

    #[test]
    fn cached_blit_translates_offscreen_rows_without_reprogramming_pitch() {
        let mode=mode_1024x768x16();
        let mut arena=crate::vram_arena::VramArena::new();
        arena.configure(mode.lfb_size,mode.lfb_size,128*1024,mode.lfb_size+128*1024).unwrap();
        let h=arena.allocate_scanlines(&mode,16,8).unwrap();
        let mut engine=Trident2dEngine::new();
        let mut bus=MockBus::default();
        let mut pio=MockPio::default();
        engine.configure_mode(&mut bus,&mut pio,&mode).unwrap();
        bus.writes.clear();
        let req=VbeBlitReq {src_x:2,src_y:1,dst_x:10,dst_y:20,w:4,h:4,rop:VBE_ROP_SRCCOPY};
        assert_eq!(engine.blit_cached(&mut bus,&mode,&arena,h,&req),Ok(()));
        assert!(bus.writes.contains(&(XP_REG_SRC_XY,(2<<16)|769,4)));
        assert!(bus.writes.contains(&(XP_REG_DST_XY,(10<<16)|20,4)));
        assert!(!bus.writes.iter().any(|w|w.0==XP_REG_SRC_OFFSET||w.0==XP_REG_DST_OFFSET));
        arena.free(h).unwrap();
        bus.writes.clear();
        assert!(engine.blit_cached(&mut bus,&mode,&arena,h,&req).is_err());
        assert!(bus.writes.is_empty());
    }

    fn mode_4096x1024x32() -> VbeModeDesc {
        VbeModeDesc {
            width: 4096,
            height: 1024,
            pitch: 4096 * 4,
            bpp: 32,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
            lfb_phys: 0xFC00_0000,
            lfb_size: 4096 * 1024 * 4,
            mode_num: 0,
            reserved: 0,
        }
    }

    #[test]
    fn oversized_pitch_modes_are_rejected_instead_of_wrapping_stride() {
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();

        // 4096 wide at 32bpp: pitch_px = 4096 and the depth shift is
        // 20, so the encoded offset would wrap to 0. The mode is
        // valid per the ABI, so the GE must refuse it (the caller
        // then falls back to the software engine), never arm with a
        // wrapped stride.
        let wide = mode_4096x1024x32();
        assert_eq!(wide.validate(), Ok(()));
        assert_eq!(
            engine.configure_mode(&mut bus, &mut pio, &wide),
            Err(VBE_ERR_INVALID_MODE)
        );
        assert!(!engine.is_hw_ready());

        // Same wrap at 16bpp via an oversized pitch rather than an
        // oversized width: pitch_px = 8192, shift 19.
        let fat_pitch = VbeModeDesc {
            pitch: 16384,
            lfb_size: 16384 * 768,
            ..mode_1024x768x16()
        };
        assert_eq!(
            engine.configure_mode(&mut bus, &mut pio, &fat_pitch),
            Err(VBE_ERR_INVALID_MODE)
        );
        assert!(!engine.is_hw_ready());

        // Control: the ordinary qualified mode still configures.
        let mode = mode_1024x768x16();
        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));
        assert!(engine.is_hw_ready());
    }

    #[test]
    fn reprogram_pitch_rewrites_stride_and_degrades_when_unencodable() {
        let mode = mode_1024x768x16();
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();
        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));
        assert!(engine.is_hw_ready());
        bus.writes.clear();

        // Adopt a wider pitch: both offset registers take the new
        // encoding and OPER is refreshed with the 0x40 bit set, in
        // the same shape configure_mode writes them.
        let wide = VbeModeDesc { pitch: 4096, lfb_size: 4096 * 768, ..mode };
        engine.reprogram_pitch(&mut bus, &wide);
        let (_d, _s, oper, v1) = Trident2dEngine::compute_mode_params(&wide).unwrap();
        assert!(bus.writes.contains(&(XP_REG_OPER, (oper | 0x40) as u32, 1)));
        assert!(bus.writes.contains(&(XP_REG_DST_OFFSET, v1, 4)));
        assert!(bus.writes.contains(&(XP_REG_SRC_OFFSET, v1, 4)));
        assert_eq!(engine.active_pitch, 4096);
        assert!(engine.is_hw_ready());

        // A pitch the GE cannot encode (24bpp pitch not divisible
        // by 3) degrades the engine to software instead of arming
        // it with a stride it cannot represent.
        let unencodable = VbeModeDesc {
            bpp: 24,
            pitch: 4112,
            lfb_size: 4112 * 768,
            ..mode
        };
        assert!(Trident2dEngine::compute_mode_params(&unencodable).is_none());
        engine.reprogram_pitch(&mut bus, &unencodable);
        assert!(!engine.is_hw_ready());
    }

    #[test]
    fn wait_idle_timeout_clears_hw_ready() {
        let mut engine = Trident2dEngine::new();
        engine.hw_ready = true;
        let mut bus = MockBus {
            status: XP_STATUS_BUSY,
            ..Default::default()
        };
        assert_eq!(engine.wait_idle(&mut bus), Err(VBE_ERR_HW_TIMEOUT));
        assert!(!engine.is_hw_ready());
    }

    #[test]
    fn configure_timeout_keeps_previous_mode_parameters() {
        let mode = mode_1024x768x16();
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();
        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));
        assert!(engine.is_hw_ready());

        // The GE wedges before the next configure completes: the
        // engine must report not-ready, and the parameters of the
        // mode that was actually in force must survive, because
        // nothing new was ever successfully programmed.
        bus.status = XP_STATUS_BUSY;
        let other = VbeModeDesc {
            width: 800,
            height: 600,
            pitch: 1600,
            lfb_size: 1600 * 600,
            ..mode_1024x768x16()
        };
        assert_eq!(
            engine.configure_mode(&mut bus, &mut pio, &other),
            Err(VBE_ERR_HW_TIMEOUT)
        );
        assert!(!engine.is_hw_ready());
        assert_eq!(engine.active_pitch, mode.pitch);
        assert_eq!(engine.active_bpp, mode.bpp);
    }

    #[test]
    fn release_timeout_retains_mmio_ownership() {
        let mut engine = Trident2dEngine::new();
        engine.mmio_enabled = true;
        engine.hw_ready = true;
        let mut bus = MockBus {
            status: XP_STATUS_BUSY,
            ..Default::default()
        };
        let mut pio = SiliconPio::new();
        pio.regs[0x39] = 0x01;
        assert_eq!(engine.release_hw(&mut bus, &mut pio), Err(VBE_ERR_HW_TIMEOUT));
        assert!(engine.mmio_enabled);
        // The timed-out release never reached the register: no port
        // writes at all, and the MMIO-enable bit is still set, so
        // the retry below starts from the true register state.
        assert!(pio.data_writes().is_empty());
        assert_eq!(pio.regs[0x39], 0x01);
        bus.status = 0;
        assert_eq!(engine.release_hw(&mut bus, &mut pio), Ok(()));
        assert!(!engine.mmio_enabled);
        assert_eq!(pio.regs[0x39], 0x00);
    }

    #[test]
    fn release_hw_preserves_crtc39_other_bits_via_legacy_ports() {
        // Silicon verdict (VCURP2.LOG): CRTC 0x39 holds 0x04
        // through the legacy ports while the BAR1 MMIO mirror
        // reads FF, so the old mirrored read-modify-write would
        // have written back 0xFE. Model the register file the way
        // silicon behaves — the ports return the stored value —
        // seed 0x39 with another bit set beside the MMIO-enable
        // bit, and prove release clears only bit 0.
        let mut engine = Trident2dEngine::new();
        engine.mmio_enabled = true;
        engine.hw_ready = true;
        let mut bus = MockBus::default();
        let mut pio = SiliconPio::new();
        pio.regs[0x39] = 0x04 | 0x01;
        assert_eq!(engine.release_hw(&mut bus, &mut pio), Ok(()));
        assert_eq!(pio.regs[0x39], 0x04);
        assert!(!engine.mmio_enabled);
        assert!(!engine.hw_ready);
        // The clear went through the ports as a single data write
        // of the preserved value, the index port was never read,
        // and the MMIO bus saw no CRTC traffic at all.
        assert_eq!(pio.data_writes(), vec![(0x39, 0x04)]);
        assert_eq!(pio.index_reads.get(), 0);
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn xp_configure_fill_and_blit_emit_verified_register_sequences() {
        let mode = mode_1024x768x16();
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();

        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));
        assert!(engine.is_hw_ready());
        // 16bpp depth=1, stride_bytes=2048 -> hint=0x08 -> oper=0x09, eng_oper=0x49.
        // The register itself is programmed with eng_oper (0x40 bit set)
        // at configure time, so no op depends on a fill having run first.
        // pitch_px = 1024, shift = 19 -> v1 = 1024 << 19 = 0x2000_0000
        assert_eq!(engine.eng_oper, 0x49);
        assert_eq!(
            bus.writes,
            vec![
                (XP_REG_OPER, 0x49, 1),
                (XP_REG_DST_OFFSET, 1024 << 19, 4),
                (XP_REG_SRC_OFFSET, 1024 << 19, 4),
                (XP_REG_CLIP_CTL, 0x03, 1),
            ]
        );

        // Test Solid Fill (16bpp color 0xF800 replicated to 0xF800_F800)
        bus.writes.clear();
        let fill = VbeFillReq {
            x: 10,
            y: 20,
            w: 100,
            h: 50,
            color: 0xF800,
            rop: VBE_ROP_PATCOPY,
        };
        assert_eq!(engine.fill_rect(&mut bus, &mode, &fill), Ok(()));
        assert_eq!(
            bus.writes,
            vec![
                (XP_REG_ROP, 0xF0, 1),
                (XP_REG_FG_COLOR, 0xF800_F800, 4),
                (XP_REG_DRAW_MODE, XP_MODE_SOLIDFILL, 4),
                (XP_REG_DIM_WH, (100 << 16) | 50, 4),
                (XP_REG_DST_XY, (10 << 16) | 20, 4),
                (XP_REG_COMMAND, XP_CMD_GE_BLT as u32, 1),
                (XP_REG_OPER, 0x49, 1),
            ]
        );

        // Test overlapping BitBLT downward + rightward (YNEG, sy=10 < dy=20)
        bus.writes.clear();
        let blit = VbeBlitReq {
            src_x: 10,
            src_y: 10,
            dst_x: 10,
            dst_y: 20,
            w: 32,
            h: 16,
            rop: VBE_ROP_SRCCOPY,
        };
        assert_eq!(engine.bit_blt(&mut bus, &mode, &blit), Ok(()));
        assert_eq!(
            bus.writes,
            vec![
                (XP_REG_DRAW_MODE, XP_MODE_SCR2SCR | XP_DIR_YNEG, 4),
                (XP_REG_ROP, 0xCC, 1),
                (XP_REG_FG_COLOR, 0xFFFF_FFFF, 4),
                (XP_REG_SRC_XY, (10 << 16) | 25, 4), // sy + h - 1 = 25
                (XP_REG_DST_XY, (10 << 16) | 35, 4), // dy + h - 1 = 35
                (XP_REG_DIM_WH, (32 << 16) | 16, 4),
                (XP_REG_OPER, 0x49, 1),
                (XP_REG_COMMAND, XP_CMD_GE_BLT as u32, 1),
            ]
        );

        // Release HW clears PCIReg bit 0 through the legacy CRTC
        // ports (the MMIO mirror's reads are broken on silicon).
        bus.writes.clear();
        let mut rel_pio = SiliconPio::new();
        rel_pio.regs[0x39] = 0x01;
        assert_eq!(engine.release_hw(&mut bus, &mut rel_pio), Ok(()));
        assert!(!engine.is_hw_ready());
        assert_eq!(rel_pio.regs[0x39] & 0x01, 0);
    }

    #[test]
    fn downward_blit_before_any_fill_programs_oper() {
        // Regression for the silicon failure where a downward
        // screen-to-screen copy issued before the session's first fill
        // left the destination untouched and damaged rows below the
        // rectangle: OPER only reached the register (with its 0x40 bit)
        // as a side effect of fill_rect, so the blit's execution
        // depended on session history. This is the failing history —
        // configure, then a downward overlapping blit with NO fill in
        // between — and the blit must program OPER = eng_oper itself,
        // before its COMMAND.
        let mode = mode_1024x768x16();
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();

        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));
        // Configure alone must already leave the register holding
        // eng_oper, 0x40 bit included.
        assert_eq!(bus.writes[0], (XP_REG_OPER, engine.eng_oper as u32, 1));
        assert_eq!(engine.eng_oper & 0x40, 0x40);

        bus.writes.clear();
        let blit = VbeBlitReq {
            src_x: 10,
            src_y: 10,
            dst_x: 10,
            dst_y: 20,
            w: 32,
            h: 16,
            rop: VBE_ROP_SRCCOPY,
        };
        assert_eq!(engine.bit_blt(&mut bus, &mode, &blit), Ok(()));
        assert_eq!(
            bus.writes,
            vec![
                (XP_REG_DRAW_MODE, XP_MODE_SCR2SCR | XP_DIR_YNEG, 4),
                (XP_REG_ROP, 0xCC, 1),
                (XP_REG_FG_COLOR, 0xFFFF_FFFF, 4),
                (XP_REG_SRC_XY, (10 << 16) | 25, 4),
                (XP_REG_DST_XY, (10 << 16) | 35, 4),
                (XP_REG_DIM_WH, (32 << 16) | 16, 4),
                (XP_REG_OPER, engine.eng_oper as u32, 1),
                (XP_REG_COMMAND, XP_CMD_GE_BLT as u32, 1),
            ]
        );
    }

    #[test]
    fn ge_blit_passes_the_full_rop3_byte_through_and_ge_fill_programs_the_reduced_byte() {
        // Blits program the caller's ROP3 byte into 0x2127
        // verbatim — their S is a real framebuffer source.
        // Fills program the byte reduced under S := P (see
        // `rop3_fill_reduced`): silicon proved an S-dependent
        // byte wedges the GE in SOLIDFILL (VBEACCQ leg,
        // 2026-12-01), and the reduced byte computes the
        // identical function under the ABI's fill convention.
        // Both ops still refuse a field that is not a byte.
        let mode = mode_1024x768x16();
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();
        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));

        // (field, byte the fill must program) — the fill
        // expectations are the hand-worked reductions.
        for (rop, fill_byte) in [
            (0x01u32, 0x05u32),
            (0x66, 0x5A),
            (0x88, 0xA0),
            (0xBB, 0xAF),
            (0xF0, 0xF0),
            (0xFF, 0xFF),
        ] {
            bus.writes.clear();
            let fill = VbeFillReq { x: 1, y: 2, w: 8, h: 8, color: 0x1234, rop };
            assert_eq!(engine.fill_rect(&mut bus, &mode, &fill), Ok(()), "fill rop={rop:#x}");
            assert_eq!(bus.writes[0], (XP_REG_ROP, fill_byte, 1), "fill rop={rop:#x}");
            bus.writes.clear();
            let blit = VbeBlitReq {
                src_x: 1, src_y: 2, dst_x: 40, dst_y: 2, w: 8, h: 8, rop,
            };
            assert_eq!(engine.bit_blt(&mut bus, &mode, &blit), Ok(()), "blit rop={rop:#x}");
            assert_eq!(
                bus.writes[1],
                (XP_REG_ROP, rop, 1),
                "blit rop={rop:#x} (after DRAW_MODE)"
            );
        }
        // The v1.0 shorthand still lands as the op's default.
        bus.writes.clear();
        let fill0 = VbeFillReq { x: 1, y: 2, w: 8, h: 8, color: 0, rop: 0 };
        assert_eq!(engine.fill_rect(&mut bus, &mode, &fill0), Ok(()));
        assert_eq!(bus.writes[0], (XP_REG_ROP, 0xF0, 1));
        // A field with bits above bit 7 is refused by both ops,
        // with no register traffic.
        bus.writes.clear();
        let bad_fill = VbeFillReq { rop: 0x1F0, ..fill0 };
        assert_eq!(
            engine.fill_rect(&mut bus, &mode, &bad_fill),
            Err(VBE_ERR_UNSUPPORTED)
        );
        let bad_blit = VbeBlitReq {
            src_x: 1, src_y: 2, dst_x: 40, dst_y: 2, w: 8, h: 8, rop: 0x1CC,
        };
        assert_eq!(
            engine.bit_blt(&mut bus, &mode, &bad_blit),
            Err(VBE_ERR_UNSUPPORTED)
        );
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn ge_pattern_fill_emits_the_mono_pattern_sequence() {
        let mode = mode_1024x768x16();
        let mut engine = Trident2dEngine::new();
        let mut bus = MockBus::default();
        let mut pio = MockPio::default();
        assert_eq!(engine.configure_mode(&mut bus, &mut pio, &mode), Ok(()));
        bus.writes.clear();

        let req = VbePatternFillReq {
            x: 3, y: 5, w: 17, h: 11,
            fg: 0xF800, bg: 0x001F,
            pattern_lo: 0x1020_4080,
            pattern_hi: 0x0102_0408,
            flags: 0,
        };
        assert_eq!(engine.pattern_fill(&mut bus, &mode, &req), Ok(()));
        assert_eq!(
            bus.writes,
            vec![
                (XP_REG_PATTERN_LO, 0x1020_4080, 4),
                (XP_REG_PATTERN_HI, 0x0102_0408, 4),
                (XP_REG_FG_COLOR, 0xF800_F800, 4),
                (XP_REG_BG_COLOR, 0x001F_001F, 4),
                (XP_REG_ROP, 0xF0, 1),
                (XP_REG_DRAW_MODE, XP_MODE_PATMONO | XP_DRAW_PATTERN_XAA_BITS, 4),
                (XP_REG_DIM_WH, (17 << 16) | 11, 4),
                (XP_REG_DST_XY, (3 << 16) | 5, 4),
                (XP_REG_COMMAND, XP_CMD_GE_BLT as u32, 1),
                (XP_REG_OPER, 0x49, 1),
            ]
        );

        // Transparent background: the same sequence plus the
        // transparency bit in DRAW_MODE, nothing else changes.
        bus.writes.clear();
        let treq = VbePatternFillReq { flags: VBE_PF_TRANSPARENT_BG, ..req };
        assert_eq!(engine.pattern_fill(&mut bus, &mode, &treq), Ok(()));
        assert_eq!(
            bus.writes[5],
            (
                XP_REG_DRAW_MODE,
                XP_MODE_PATMONO | XP_DRAW_PATTERN_XAA_BITS | XP_DRAW_TRANSPARENT,
                4
            )
        );
        assert_eq!(bus.writes.len(), 10);

        // Unknown flag bits refuse before any register traffic.
        bus.writes.clear();
        let bad = VbePatternFillReq { flags: 0x8000_0000, ..req };
        assert_eq!(
            engine.pattern_fill(&mut bus, &mode, &bad),
            Err(VBE_ERR_INVALID_RECT)
        );
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn pattern_upload_dwords_are_the_abi_dwords_verbatim() {
        // The upload permutation an earlier build derived
        // from one leg's mismatch count was refuted by its
        // own re-run (identical counts); the upload is the
        // request's dwords unchanged.
        let req = VbePatternFillReq {
            x: 0, y: 0, w: 1, h: 1,
            fg: 0, bg: 0,
            pattern_lo: 0x1020_40C0,
            pattern_hi: 0x0102_0408,
            flags: 0,
        };
        assert_eq!(
            Trident2dEngine::pattern_upload_dwords(&req),
            (0x1020_40C0, 0x0102_0408)
        );
    }
}
