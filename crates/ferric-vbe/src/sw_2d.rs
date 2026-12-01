//! Clean software Linear Framebuffer (LFB) 2D engine.
//!
//! Pure `#![no_std]` Rust, strictly 386-safe, zero panics on invalid input,
//! supporting 8bpp, 15bpp, 16bpp, 24bpp, and 32bpp packed-pixel formats and
//! overlap-safe screen-to-screen `BitBlt`.

use abi::vbe_abi::{
    VBE_ERR_INVALID_MODE, VBE_ERR_INVALID_RECT, VBE_ERR_UNSUPPORTED, VBE_OK, VBE_PF_TRANSPARENT_BG,
    VBE_ROP_PATCOPY, VBE_ROP_SRCCOPY, VbeBlitReq, VbeFillReq, VbeModeDesc, VbePatternFillReq,
    VbeUploadReq,
};

/// Resolve a request's `rop` field to the effective ROP3 byte:
/// 0 is the ABI's default shorthand (the caller supplies the
/// op's default), any other value up to 0xFF is the literal
/// byte, and a value with bits above bit 7 is not a ROP3 at all
/// (`None`, which every engine answers with
/// `VBE_ERR_UNSUPPORTED`). One resolution, shared by both
/// engines and the surface arena, so the field means the same
/// thing on every path.
pub const fn rop3_effective(field: u32, default: u8) -> Option<u8> {
    if field == 0 {
        Some(default)
    } else if field <= 0xFF {
        Some(field as u8)
    } else {
        None
    }
}

/// Reduce a ROP3 byte under the fill convention S := P: the
/// ABI defines a fill's source operand as the pattern, so the
/// function a fill must compute is the original table with
/// the source bit replaced by the pattern bit throughout.
/// The reduced byte's table never varies with S, and for
/// every (P, D) it yields exactly what the original yields
/// at S = P — the software engine evaluates the original
/// byte with S tied to P, so both engines compute the same
/// function when the GE is handed the reduced byte.
///
/// The reduction is a hardware necessity, not just algebra:
/// on the 8820 a solid fill whose byte depends on S never
/// retires (VBEACCQ silicon leg, 2026-12-01 — the 0xCC case
/// wedged the GE, and the provider's latched fault turned
/// every later op in the session into HW_TIMEOUT). In
/// SOLIDFILL the engine has no framebuffer source to feed
/// an S-dependent table; the pattern is the only source a
/// fill has, which is what the ABI's convention already
/// says. Blits keep the verbatim byte: their S is a real
/// framebuffer source, read in SCR2SCR mode.
pub const fn rop3_fill_reduced(rop: u8) -> u8 {
    let mut out = 0u8;
    let mut idx = 0u8;
    while idx < 8 {
        // Output index (P, S, D): the bit is the input's bit
        // at (P, P, D) — S's slot takes P's value, so both S
        // halves of the output table come out identical.
        let src = (idx & 4) | ((idx & 4) >> 1) | (idx & 1);
        if (rop >> src) & 1 != 0 {
            out |= 1 << idx;
        }
        idx += 1;
    }
    out
}

/// Evaluate a ROP3 byte for one pixel — the scalar reference
/// every engine and test in this crate is measured against.
///
/// The byte is a truth table over the Pattern, Source and
/// Destination bits: for each bit position, the result bit is
/// bit `(P << 2) | (S << 1) | D` of `rop`. The evaluation uses
/// the minterm expansion — OR together the conjunctions the
/// table marks 1 — which is the truth table restated in word
/// operations, so the correspondence can be checked by reading
/// one against the other. `mask` confines the result to the
/// stored pixel width; complements are taken before masking,
/// which is sound because every term is ANDed with a masked
/// operand or its complement and the final AND discards the
/// rest.
///
/// The sixteen ROP2-class codes (the binary ops) are the ROP3
/// bytes whose table does not depend on P; their byte is the
/// 4-bit (S, D) table repeated in both halves: 0x00 = 0
/// (BLACKNESS), 0x11 = ~(S|D) (NOTSRCERASE), 0x22 = ~S&D,
/// 0x33 = ~S (NOTSRCCOPY), 0x44 = S&~D (SRCERASE), 0x55 = ~D
/// (DSTINVERT), 0x66 = S^D (SRCINVERT), 0x77 = ~(S&D),
/// 0x88 = S&D (SRCAND), 0x99 = ~(S^D), 0xAA = D, 0xBB = ~S|D
/// (MERGEPAINT), 0xCC = S (SRCCOPY), 0xDD = S|~D, 0xEE = S|D
/// (SRCPAINT), 0xFF = 1 (WHITENESS). The tests pin each of
/// these against its boolean function, so the mapping is
/// verified, not just asserted here.
pub fn rop3_apply(rop: u8, p: u32, s: u32, d: u32, mask: u32) -> u32 {
    let mut out = 0u32;
    let mut idx = 0u32;
    while idx < 8 {
        if (rop >> idx) & 1 != 0 {
            let term = (if idx & 4 != 0 { p } else { !p })
                & (if idx & 2 != 0 { s } else { !s })
                & (if idx & 1 != 0 { d } else { !d });
            out |= term;
        }
        idx += 1;
    }
    out & mask
}

/// The stored-pixel mask for a packed format of `bytes_pp`
/// bytes: ROP evaluation is confined to the stored width, so
/// e.g. a 15bpp pixel's unused top bit is never invented by a
/// complement.
#[inline]
pub const fn pixel_mask(bytes_pp: usize) -> u32 {
    match bytes_pp {
        1 => 0xFF,
        2 => 0xFFFF,
        3 => 0x00FF_FFFF,
        _ => 0xFFFF_FFFF,
    }
}

/// Load one stored pixel (little-endian, `bytes.len()` bytes).
#[inline]
pub fn load_pixel(bytes: &[u8]) -> u32 {
    let mut v = 0u32;
    for (i, b) in bytes.iter().enumerate() {
        v |= (*b as u32) << (8 * i);
    }
    v
}

/// Store one stored pixel (little-endian, `bytes.len()` bytes).
/// Volatile stores, like the rest of this module: framebuffer
/// writes must not be elided or merged by the compiler.
#[inline]
pub fn store_pixel(bytes: &mut [u8], val: u32) {
    let ptr = bytes.as_mut_ptr();
    for i in 0..bytes.len() {
        // SAFETY: i is within the caller's validated pixel slice.
        unsafe { core::ptr::write_volatile(ptr.add(i), (val >> (8 * i)) as u8); }
    }
}

/// Fill a rectangle `[x, x+w) x [y, y+h)` in `lfb` with a native-format `color`.
///
/// The ROP3 byte is applied with the ABI's fill convention
/// (P = colour, S tied to P, D = the destination pixel); the
/// PATCOPY case — the only one v1.0 could express — keeps the
/// packed fast path, and every other byte takes the per-pixel
/// reference path.
pub fn sw_fill_rect(lfb: &mut [u8], mode: &VbeModeDesc, req: &VbeFillReq) -> Result<(), u32> {
    let bytes_pp = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)? as usize;
    req.validate_bounds(mode)?;
    if req.w == 0 || req.h == 0 {
        return Ok(());
    }
    let Some(rop) = rop3_effective(req.rop, VBE_ROP_PATCOPY as u8) else {
        return Err(VBE_ERR_UNSUPPORTED);
    };
    let pitch = mode.pitch as usize;
    let x0 = req.x as usize;
    let y0 = req.y as usize;
    let w = req.w as usize;
    let h = req.h as usize;

    let last_row_end = (y0 + h - 1)
        .checked_mul(pitch)
        .and_then(|r| r.checked_add((x0 + w).checked_mul(bytes_pp)?))
        .ok_or(VBE_ERR_INVALID_RECT)?;
    if last_row_end > lfb.len() {
        return Err(VBE_ERR_INVALID_RECT);
    }

    if rop == VBE_ROP_PATCOPY as u8 {
        let x_byte_off = x0 * bytes_pp;
        let row_bytes = w * bytes_pp;
        if x_byte_off == 0 && row_bytes == pitch {
            fill_packed(&mut lfb[y0 * pitch..last_row_end], bytes_pp, req.color);
        } else {
            for row in 0..h {
                let start = (y0 + row) * pitch + x_byte_off;
                fill_packed(&mut lfb[start..start + row_bytes], bytes_pp, req.color);
            }
        }
        return Ok(());
    }

    let mask = pixel_mask(bytes_pp);
    let p = req.color & mask;
    for row in 0..h {
        for col in 0..w {
            let off = (y0 + row) * pitch + (x0 + col) * bytes_pp;
            let d = load_pixel(&lfb[off..off + bytes_pp]);
            store_pixel(&mut lfb[off..off + bytes_pp], rop3_apply(rop, p, p, d, mask));
        }
    }

    Ok(())
}

/// Fill a rectangle with a monochrome 8x8 pattern expanded to
/// two colours (`VbePatternFillReq`). Pixel semantics are the
/// ABI's: the pattern is anchored to the framebuffer origin, a
/// set bit paints `fg`, a clear bit paints `bg` — or nothing,
/// when the transparent-background flag is set. The hardware
/// path must produce these exact pixels (the Phase 2 ruling's
/// pixel-identity requirement), which is why the expansion is
/// defined here once, against `VbePatternFillReq::pattern_bit`.
pub fn sw_pattern_fill(lfb: &mut [u8], mode: &VbeModeDesc, req: &VbePatternFillReq) -> Result<(), u32> {
    let bytes_pp = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)? as usize;
    if req.flags & !VBE_PF_TRANSPARENT_BG != 0 {
        return Err(VBE_ERR_INVALID_RECT);
    }
    req.validate_bounds(mode)?;
    if req.w == 0 || req.h == 0 {
        return Ok(());
    }
    let pitch = mode.pitch as usize;
    let x0 = req.x as usize;
    let y0 = req.y as usize;
    let w = req.w as usize;
    let h = req.h as usize;

    let last_row_end = (y0 + h - 1)
        .checked_mul(pitch)
        .and_then(|r| r.checked_add((x0 + w).checked_mul(bytes_pp)?))
        .ok_or(VBE_ERR_INVALID_RECT)?;
    if last_row_end > lfb.len() {
        return Err(VBE_ERR_INVALID_RECT);
    }

    let mask = pixel_mask(bytes_pp);
    let fg = req.fg & mask;
    let bg = req.bg & mask;
    let transparent = req.flags & VBE_PF_TRANSPARENT_BG != 0;
    for row in 0..h {
        let y = y0 + row;
        for col in 0..w {
            let x = x0 + col;
            let off = y * pitch + x * bytes_pp;
            if req.pattern_bit(x as u32, y as u32) {
                store_pixel(&mut lfb[off..off + bytes_pp], fg);
            } else if !transparent {
                store_pixel(&mut lfb[off..off + bytes_pp], bg);
            }
        }
    }

    Ok(())
}

/// Native packed color, little endian. Work in aligned four-byte stores
/// when possible; prefix and tail never cross the validated slice.
/// For RGB888 the 12-byte period preserves the three-byte pixel phase.
/// Volatile stores avoid compiler elision/reordering of framebuffer writes.
fn fill_packed(dst: &mut [u8], bytes_pp: usize, color: u32) {
    let c = color.to_le_bytes();
    let mut pattern = [0u8; 12];
    for (i, p) in pattern.iter_mut().enumerate() {
        *p = c[i % bytes_pp];
    }
    let ptr = dst.as_mut_ptr();
    let mut i = 0usize;
    while i < dst.len() && ((ptr as usize + i) & 3) != 0 {
        // SAFETY: i is within the validated destination slice.
        unsafe { core::ptr::write_volatile(ptr.add(i), pattern[i % bytes_pp]); }
        i += 1;
    }
    let phase = i % bytes_pp;
    let mut words = [0u32; 3];
    let period_words = if bytes_pp == 3 { 3 } else { 1 };
    for (w, word) in words.iter_mut().take(period_words).enumerate() {
        let j = phase + w * 4;
        *word = u32::from_le_bytes([
            c[j % bytes_pp], c[(j + 1) % bytes_pp],
            c[(j + 2) % bytes_pp], c[(j + 3) % bytes_pp],
        ]).to_le();
    }
    while dst.len() - i >= period_words * 4 {
        for (w, word) in words.iter().take(period_words).enumerate() {
            // SAFETY: prefix aligns the address; the full period fits in dst.
            unsafe { core::ptr::write_volatile(ptr.add(i + w * 4).cast::<u32>(), *word); }
        }
        i += period_words * 4;
    }
    while i < dst.len() {
        // SAFETY: the scalar tail remains inside the slice.
        unsafe { core::ptr::write_volatile(ptr.add(i), c[i % bytes_pp]); }
        i += 1;
    }
}

/// Copy packed source pixels into a validated, pitched destination.
/// Does not touch row padding; source is already staged in caller-owned RAM.
pub fn sw_upload(lfb: &mut [u8], mode: &VbeModeDesc, req: &VbeUploadReq, src: &[u8]) -> Result<(), u32> {
    let row = req.validate(mode)? as usize;
    let pitch = mode.pitch as usize;
    let bytes = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)? as usize;
    if src.len() != req.payload_bytes as usize || pitch < mode.width as usize * bytes {
        return Err(VBE_ERR_INVALID_RECT);
    }
    let x = req.x as usize * bytes;
    let y = req.y as usize;
    let h = req.h as usize;
    let end = (y + h - 1).checked_mul(pitch)
        .and_then(|r| r.checked_add(x + row)).ok_or(VBE_ERR_INVALID_RECT)?;
    if end > lfb.len() { return Err(VBE_ERR_INVALID_RECT); }
    for i in 0..h {
        let dst = &mut lfb[(y+i)*pitch+x..(y+i)*pitch+x+row];
        let src_row = &src[i*row..(i+1)*row];
        let mut j = 0;
        // Align destination for packed stores; source can be unaligned.
        while j < row && (dst.as_ptr() as usize + j) & 3 != 0 {
            unsafe { core::ptr::write_volatile(dst.as_mut_ptr().add(j), src_row[j]); }
            j += 1;
        }
        while row - j >= 4 {
            let word = u32::from_le_bytes([src_row[j],src_row[j+1],src_row[j+2],src_row[j+3]]).to_le();
            unsafe { core::ptr::write_volatile(dst.as_mut_ptr().add(j).cast::<u32>(), word); }
            j += 4;
        }
        while j < row {
            unsafe { core::ptr::write_volatile(dst.as_mut_ptr().add(j), src_row[j]); }
            j += 1;
        }
    }
    Ok(())
}

/// Overlap-safe screen-to-screen BitBLT within `lfb`.
///
/// The ROP3 byte is applied with the ABI's blit convention
/// (S = source pixel, D = destination pixel, P = all-ones).
/// SRCCOPY keeps the memmove paths; every other byte takes the
/// per-pixel path, which iterates in the same snapshot order
/// the memmove paths guarantee — rows bottom-up when the
/// destination is below the source, columns right-to-left when
/// it is right of it — so a source pixel is always read before
/// the write that could overwrite it, and each destination
/// pixel's D is its own pre-operation value. A self-copy
/// (source origin == destination origin) is a no-op only under
/// SRCCOPY, the one byte where the truth table says so; under
/// any other byte it executes per-pixel like any overlap.
pub fn sw_bit_blt(lfb: &mut [u8], mode: &VbeModeDesc, req: &VbeBlitReq) -> Result<(), u32> {
    let bytes_pp = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)? as usize;
    req.validate_bounds(mode)?;
    if req.w == 0 || req.h == 0 {
        return Ok(());
    }

    let Some(rop) = rop3_effective(req.rop, VBE_ROP_SRCCOPY as u8) else {
        return Err(VBE_ERR_UNSUPPORTED);
    };
    if rop == VBE_ROP_SRCCOPY as u8 && req.src_x == req.dst_x && req.src_y == req.dst_y {
        return Ok(());
    }
    let pitch = mode.pitch as usize;
    let sx = req.src_x as usize;
    let sy = req.src_y as usize;
    let dx = req.dst_x as usize;
    let dy = req.dst_y as usize;
    let w = req.w as usize;
    let h = req.h as usize;

    let src_end = (sy + h - 1)
        .checked_mul(pitch)
        .and_then(|r| r.checked_add((sx + w).checked_mul(bytes_pp)?))
        .ok_or(VBE_ERR_INVALID_RECT)?;
    let dst_end = (dy + h - 1)
        .checked_mul(pitch)
        .and_then(|r| r.checked_add((dx + w).checked_mul(bytes_pp)?))
        .ok_or(VBE_ERR_INVALID_RECT)?;
    if src_end > lfb.len() || dst_end > lfb.len() {
        return Err(VBE_ERR_INVALID_RECT);
    }

    let row_bytes = w * bytes_pp;
    let sx_off = sx * bytes_pp;
    let dx_off = dx * bytes_pp;

    if rop != VBE_ROP_SRCCOPY as u8 {
        let mask = pixel_mask(bytes_pp);
        let copy_bottom_up = dy > sy;
        let copy_right_first = dx > sx;
        for step in 0..h {
            let row = if copy_bottom_up { h - 1 - step } else { step };
            for cstep in 0..w {
                let col = if copy_right_first { w - 1 - cstep } else { cstep };
                let soff = (sy + row) * pitch + (sx + col) * bytes_pp;
                let doff = (dy + row) * pitch + (dx + col) * bytes_pp;
                let s = load_pixel(&lfb[soff..soff + bytes_pp]);
                let d = load_pixel(&lfb[doff..doff + bytes_pp]);
                store_pixel(&mut lfb[doff..doff + bytes_pp], rop3_apply(rop, mask, s, d, mask));
            }
        }
        return Ok(());
    }

    let copy_bottom_up = dy > sy;
    // A tightly packed full-width rectangle is one contiguous memmove.
    // Do not include padding or pixels outside a partial-width request.
    if sx_off == 0 && dx_off == 0 && row_bytes == pitch {
        let src_start = sy * pitch;
        let dst_start = dy * pitch;
        lfb.copy_within(src_start..src_end, dst_start);
        return Ok(());
    }

    for step in 0..h {
        let row = if copy_bottom_up { h - 1 - step } else { step };
        let src_start = (sy + row) * pitch + sx_off;
        let dst_start = (dy + row) * pitch + dx_off;
        // copy_within has memmove semantics, including horizontal overlap.
        lfb.copy_within(src_start..src_start + row_bytes, dst_start);
    }

    let _ = VBE_OK;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_mode(w: u16, h: u16, bpp: u8) -> VbeModeDesc {
        let bpp_bytes = u32::from(bpp).div_ceil(8);
        let pitch = (w as u32) * bpp_bytes;
        VbeModeDesc {
            width: w,
            height: h,
            pitch,
            bpp,
            red_shift: 16,
            green_shift: 8,
            blue_shift: 0,
            lfb_phys: 0xE000_0000,
            lfb_size: pitch * (h as u32),
            mode_num: 0x4112,
            reserved: 0,
        }
    }

    #[test]
    fn out_of_range_rops_leave_framebuffer_unchanged() {
        // A rop field with bits above bit 7 is not a ROP3 byte
        // at all: refused, and nothing is painted. (0x66 itself
        // is SRCINVERT since v1.4 and executes; the pixel proofs
        // for it are below.)
        let mode = test_mode(16, 16, 32);
        let mut fb = vec![0x5Au8; mode.lfb_size as usize];
        let before = fb.clone();
        let fill = VbeFillReq {
            x: 1,
            y: 1,
            w: 4,
            h: 4,
            color: 0,
            rop: 0x166,
        };
        let blit = VbeBlitReq {
            src_x: 1,
            src_y: 1,
            dst_x: 2,
            dst_y: 2,
            w: 4,
            h: 4,
            rop: 0x166,
        };
        assert_eq!(sw_fill_rect(&mut fb, &mode, &fill), Err(VBE_ERR_UNSUPPORTED));
        assert_eq!(sw_bit_blt(&mut fb, &mode, &blit), Err(VBE_ERR_UNSUPPORTED));
        assert_eq!(fb, before);
    }

    /// Independent scalar reference for the ROP3 truth table:
    /// one bit at a time, straight from the ABI's definition.
    /// `rop3_apply` (the minterm expansion) is proven against
    /// this, and the engine proofs below are proven against
    /// this — never against the code they test.
    fn ref_rop3(rop: u8, p: u32, s: u32, d: u32, stored_bits: u32) -> u32 {
        let mut out = 0u32;
        for b in 0..stored_bits {
            let idx = (((p >> b) & 1) << 2) | (((s >> b) & 1) << 1) | ((d >> b) & 1);
            out |= (((rop as u32) >> idx) & 1) << b;
        }
        out
    }

    #[test]
    fn rop3_apply_matches_the_bit_by_bit_truth_table() {
        let triples = [
            (0x0000_0000u32, 0x0000_0000u32, 0x0000_0000u32),
            (0xFFFF_FFFF, 0xFFFF_FFFF, 0xFFFF_FFFF),
            (0xA5C3_5A3C, 0x3CC3_69F0, 0x0FF0_F00F),
            (0x1234_5678, 0x9ABC_DEF0, 0x5555_AAAA),
            (0x8000_0001, 0x0001_8000, 0xDEAD_BEEF),
        ];
        for rop in 0..=0xFFu8 {
            for &(p, s, d) in &triples {
                for &(bits, mask) in &[(8u32, 0xFFu32), (16, 0xFFFF), (24, 0x00FF_FFFF), (32, 0xFFFF_FFFF)] {
                    assert_eq!(
                        rop3_apply(rop, p, s, d, mask),
                        ref_rop3(rop, p, s, d, bits),
                        "rop={rop:#04x} p={p:#x} s={s:#x} d={d:#x} bits={bits}"
                    );
                }
            }
        }
    }

    #[test]
    fn rop3_fill_reduced_never_varies_with_s_and_matches_s_tied_to_p() {
        // The fill convention evaluated two ways for every
        // byte: the reduced byte at any S must equal the
        // original byte at S = P, bit for bit — which also
        // proves the reduced table is S-constant.
        for rop in 0..=0xFFu8 {
            let reduced = rop3_fill_reduced(rop);
            for p in 0..=1u32 {
                for d in 0..=1u32 {
                    let want = rop3_apply(rop, p, p, d, 1);
                    for s in 0..=1u32 {
                        assert_eq!(
                            rop3_apply(reduced, p, s, d, 1),
                            want,
                            "rop={rop:#04x} reduced={reduced:#04x} p={p} s={s} d={d}"
                        );
                    }
                }
            }
        }
        // Spot pins, worked from the truth tables by hand:
        // SRCCOPY with S := P is PATCOPY, SRCINVERT is
        // PATINVERT, NOTSRCCOPY is NOTPAT, SRCAND is PATAND,
        // SRCPAINT is PATOR; the S-free bytes are unchanged.
        assert_eq!(rop3_fill_reduced(0xCC), 0xF0);
        assert_eq!(rop3_fill_reduced(0x66), 0x5A);
        assert_eq!(rop3_fill_reduced(0x33), 0x0F);
        assert_eq!(rop3_fill_reduced(0x88), 0xA0);
        assert_eq!(rop3_fill_reduced(0xEE), 0xFA);
        assert_eq!(rop3_fill_reduced(0xF0), 0xF0);
        assert_eq!(rop3_fill_reduced(0x00), 0x00);
        assert_eq!(rop3_fill_reduced(0xFF), 0xFF);
    }

    #[test]
    fn rop2_class_codes_are_the_named_boolean_functions() {
        // The documented mapping, verified as boolean algebra
        // over mixed-bit operands (P is an unrelated value: a
        // ROP2-class result must not depend on it).
        let s = 0x3CC3_69F0u32;
        let d = 0x0FF0_F00Fu32;
        let p = 0xA5C3_5A3Cu32;
        let m = 0xFFFF_FFFFu32;
        let cases: [(u8, u32); 16] = [
            (0x00, 0),
            (0x11, !(s | d)),
            (0x22, !s & d),
            (0x33, !s),
            (0x44, s & !d),
            (0x55, !d),
            (0x66, s ^ d),
            (0x77, !(s & d)),
            (0x88, s & d),
            (0x99, !(s ^ d)),
            (0xAA, d),
            (0xBB, !s | d),
            (0xCC, s),
            (0xDD, s | !d),
            (0xEE, s | d),
            (0xFF, m),
        ];
        for (rop, want) in cases {
            assert_eq!(rop3_apply(rop, p, s, d, m), want & m, "rop={rop:#04x}");
            assert_eq!(rop3_apply(rop, 0, s, d, m), want & m, "rop={rop:#04x} must ignore P");
        }
    }

    #[test]
    fn fill_with_every_rop3_matches_scalar_reference() {
        for bpp in [8u8, 16, 24, 32] {
            let bytes = usize::from(bpp).div_ceil(8);
            let stored_bits = (bytes * 8) as u32;
            let mask = pixel_mask(bytes);
            let mode = test_mode(13, 9, bpp);
            let pitch = mode.pitch as usize;
            let base: Vec<u8> = (0..mode.lfb_size as usize)
                .map(|i| (i.wrapping_mul(73) ^ (i >> 3)) as u8)
                .collect();
            let color = 0xA5C3_5A3Cu32;
            // Literal bytes 1..=0xFF: field 0 is the default
            // shorthand, not BLACKNESS, and is asserted as such
            // below.
            for rop in 1..=0xFFu8 {
                let mut fb = base.clone();
                let req = VbeFillReq {
                    x: 2, y: 1, w: 9, h: 7,
                    color,
                    rop: rop as u32,
                };
                assert_eq!(sw_fill_rect(&mut fb, &mode, &req), Ok(()), "bpp={bpp} rop={rop:#x}");
                for y in 0..9usize {
                    for x in 0..13usize {
                        let off = y * pitch + x * bytes;
                        let got = load_pixel(&fb[off..off + bytes]);
                        let want = if (2..11).contains(&x) && (1..8).contains(&y) {
                            let d = load_pixel(&base[off..off + bytes]);
                            ref_rop3(rop, color & mask, color & mask, d, stored_bits)
                        } else {
                            load_pixel(&base[off..off + bytes])
                        };
                        assert_eq!(got, want, "bpp={bpp} rop={rop:#04x} at ({x},{y})");
                    }
                }
            }
            // The v1.0 default shorthand paints exactly PATCOPY.
            let mut a = base.clone();
            let mut b = base.clone();
            let req0 = VbeFillReq { x: 2, y: 1, w: 9, h: 7, color, rop: 0 };
            let reqf = VbeFillReq { rop: VBE_ROP_PATCOPY, ..req0 };
            assert_eq!(sw_fill_rect(&mut a, &mode, &req0), Ok(()));
            assert_eq!(sw_fill_rect(&mut b, &mode, &reqf), Ok(()));
            assert_eq!(a, b, "bpp={bpp}: rop 0 must equal PATCOPY");
        }
    }

    #[test]
    fn blit_with_every_rop3_matches_scalar_reference() {
        for bpp in [8u8, 16, 24, 32] {
            let bytes = usize::from(bpp).div_ceil(8);
            let stored_bits = (bytes * 8) as u32;
            let mask = pixel_mask(bytes);
            let mode = test_mode(20, 12, bpp);
            let pitch = mode.pitch as usize;
            let base: Vec<u8> = (0..mode.lfb_size as usize)
                .map(|i| (i.wrapping_mul(41) ^ (i >> 2) ^ 0x5A) as u8)
                .collect();
            for rop in 1..=0xFFu8 {
                let mut fb = base.clone();
                // Disjoint source and destination rectangles.
                let req = VbeBlitReq {
                    src_x: 1, src_y: 1, dst_x: 11, dst_y: 2,
                    w: 8, h: 6, rop: rop as u32,
                };
                assert_eq!(sw_bit_blt(&mut fb, &mode, &req), Ok(()), "bpp={bpp} rop={rop:#x}");
                for y in 0..12usize {
                    for x in 0..20usize {
                        let off = y * pitch + x * bytes;
                        let got = load_pixel(&fb[off..off + bytes]);
                        let want = if (11..19).contains(&x) && (2..8).contains(&y) {
                            let soff = (y - 1) * pitch + (x - 10) * bytes;
                            let s = load_pixel(&base[soff..soff + bytes]);
                            let d = load_pixel(&base[off..off + bytes]);
                            ref_rop3(rop, mask, s, d, stored_bits)
                        } else {
                            load_pixel(&base[off..off + bytes])
                        };
                        assert_eq!(got, want, "bpp={bpp} rop={rop:#04x} at ({x},{y})");
                    }
                }
            }
            // The v1.0 default shorthand copies exactly SRCCOPY.
            let mut a = base.clone();
            let mut b = base.clone();
            let req0 = VbeBlitReq {
                src_x: 1, src_y: 1, dst_x: 11, dst_y: 2, w: 8, h: 6, rop: 0,
            };
            let reqc = VbeBlitReq { rop: VBE_ROP_SRCCOPY, ..req0 };
            assert_eq!(sw_bit_blt(&mut a, &mode, &req0), Ok(()));
            assert_eq!(sw_bit_blt(&mut b, &mode, &reqc), Ok(()));
            assert_eq!(a, b, "bpp={bpp}: rop 0 must equal SRCCOPY");
        }
    }

    #[test]
    fn blit_rop_overlap_matches_snapshot_semantics() {
        // With a ROP, an overlapping copy must read the source
        // as it was before the operation (and each destination
        // pixel's own pre-operation value), in every shift
        // direction — the property the iteration order exists
        // to guarantee.
        let mode = test_mode(16, 16, 32);
        let pitch = mode.pitch as usize;
        let base: Vec<u8> = (0..mode.lfb_size as usize)
            .map(|i| (i.wrapping_mul(97) ^ (i >> 4)) as u8)
            .collect();
        for rop in [0x66u8, 0x88, 0xEE, 0x3C] {
            for &(dx, dy) in &[(6u16, 6u16), (2, 6), (6, 2), (2, 2), (4, 4)] {
                let mut fb = base.clone();
                let req = VbeBlitReq {
                    src_x: 4, src_y: 4, dst_x: dx, dst_y: dy,
                    w: 8, h: 8, rop: rop as u32,
                };
                assert_eq!(sw_bit_blt(&mut fb, &mode, &req), Ok(()));
                for y in 0..16usize {
                    for x in 0..16usize {
                        let off = y * pitch + x * 4;
                        let got = load_pixel(&fb[off..off + 4]);
                        let want = if (dx as usize..dx as usize + 8).contains(&x)
                            && (dy as usize..dy as usize + 8).contains(&y)
                        {
                            let soff = (y - dy as usize + 4) * pitch + (x - dx as usize + 4) * 4;
                            let s = load_pixel(&base[soff..soff + 4]);
                            let d = load_pixel(&base[off..off + 4]);
                            ref_rop3(rop, 0xFFFF_FFFF, s, d, 32)
                        } else {
                            load_pixel(&base[off..off + 4])
                        };
                        assert_eq!(got, want, "rop={rop:#04x} shift=({dx},{dy}) at ({x},{y})");
                    }
                }
            }
        }
        // A self-copy under a non-copy ROP executes (it is not
        // silently a no-op): SRCINVERT of a pixel with itself is
        // black, NOTSRCCOPY inverts it.
        let mut fb = base.clone();
        let self_xor = VbeBlitReq {
            src_x: 4, src_y: 4, dst_x: 4, dst_y: 4, w: 8, h: 8, rop: 0x66,
        };
        assert_eq!(sw_bit_blt(&mut fb, &mode, &self_xor), Ok(()));
        for y in 4..12usize {
            for x in 4..12usize {
                let off = y * pitch + x * 4;
                assert_eq!(load_pixel(&fb[off..off + 4]), 0, "self-XOR at ({x},{y})");
            }
        }
    }

    #[test]
    fn pattern_fill_matches_reference_opaque_transparent_and_tiled() {
        for bpp in [8u8, 16, 32] {
            let bytes = usize::from(bpp).div_ceil(8);
            let mask = pixel_mask(bytes);
            let mode = test_mode(24, 20, bpp);
            let pitch = mode.pitch as usize;
            let sentinel = 0x69A5_5AA6u32 & mask;
            let req = VbePatternFillReq {
                x: 3, y: 5, w: 17, h: 11,
                fg: 0xF800_7E0F, // high bits above the pixel are junk on purpose: the engine must mask
                bg: 0x0BAD_F00D,
                pattern_lo: 0x1020_4080,
                pattern_hi: 0x0102_0408,
                flags: 0,
            };
            let fg = req.fg & mask;
            let bg = req.bg & mask;
            let mut fb = vec![0u8; mode.lfb_size as usize];
            for px in fb.chunks_exact_mut(bytes) {
                px.copy_from_slice(&sentinel.to_le_bytes()[..bytes]);
            }
            assert_eq!(sw_pattern_fill(&mut fb, &mode, &req), Ok(()));
            for y in 0..20usize {
                for x in 0..24usize {
                    let off = y * pitch + x * bytes;
                    let got = load_pixel(&fb[off..off + bytes]);
                    let want = if (3..20).contains(&x) && (5..16).contains(&y) {
                        if req.pattern_bit(x as u32, y as u32) { fg } else { bg }
                    } else {
                        sentinel
                    };
                    assert_eq!(got, want, "bpp={bpp} opaque at ({x},{y})");
                }
            }
            // Transparent: clear bits keep the destination.
            let mut fb2 = fb.clone();
            // Re-stage the sentinel everywhere, then paint the
            // same rect transparently over it.
            for px in fb2.chunks_exact_mut(bytes) {
                px.copy_from_slice(&sentinel.to_le_bytes()[..bytes]);
            }
            let treq = VbePatternFillReq { flags: VBE_PF_TRANSPARENT_BG, ..req };
            assert_eq!(sw_pattern_fill(&mut fb2, &mode, &treq), Ok(()));
            for y in 0..20usize {
                for x in 0..24usize {
                    let off = y * pitch + x * bytes;
                    let got = load_pixel(&fb2[off..off + bytes]);
                    let want = if (3..20).contains(&x) && (5..16).contains(&y)
                        && req.pattern_bit(x as u32, y as u32)
                    {
                        fg
                    } else {
                        sentinel
                    };
                    assert_eq!(got, want, "bpp={bpp} transparent at ({x},{y})");
                }
            }
            // Anchoring: two side-by-side fills paint exactly
            // what one wide fill paints (the pattern phase comes
            // from the framebuffer origin, not the rectangle).
            let mut one = vec![0u8; mode.lfb_size as usize];
            let mut two = vec![0u8; mode.lfb_size as usize];
            let wide = VbePatternFillReq { x: 0, y: 0, w: 16, h: 8, ..req };
            let left = VbePatternFillReq { x: 0, y: 0, w: 8, h: 8, ..req };
            let right = VbePatternFillReq { x: 8, y: 0, w: 8, h: 8, ..req };
            assert_eq!(sw_pattern_fill(&mut one, &mode, &wide), Ok(()));
            assert_eq!(sw_pattern_fill(&mut two, &mode, &left), Ok(()));
            assert_eq!(sw_pattern_fill(&mut two, &mode, &right), Ok(()));
            assert_eq!(one, two, "bpp={bpp}: tiled fills must equal one wide fill");
            // Unknown flag bits are refused before anything paints.
            let mut fb3 = vec![0u8; mode.lfb_size as usize];
            let bad = VbePatternFillReq { flags: 0x8000_0000, ..req };
            assert_eq!(sw_pattern_fill(&mut fb3, &mode, &bad), Err(VBE_ERR_INVALID_RECT));
            assert!(fb3.iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn fill_rect_all_bpps() {
        for &bpp in &[8u8, 15, 16, 24, 32] {
            let mode = test_mode(16, 16, bpp);
            let mut fb = vec![0u8; mode.lfb_size as usize];
            let color = 0x1122_3344u32;
            let req = VbeFillReq {
                x: 2,
                y: 3,
                w: 4,
                h: 5,
                color,
                rop: VBE_ROP_PATCOPY,
            };
            assert_eq!(sw_fill_rect(&mut fb, &mode, &req), Ok(()));
            let bpp_bytes = usize::from(bpp).div_ceil(8);
            let pitch = mode.pitch as usize;
            for y in 0..16usize {
                for x in 0..16usize {
                    let off = y * pitch + x * bpp_bytes;
                    let inside = (2..6).contains(&x) && (3..8).contains(&y);
                    for b in 0..bpp_bytes {
                        let expected = if inside {
                            ((color >> (b * 8)) & 0xFF) as u8
                        } else {
                            0
                        };
                        assert_eq!(fb[off + b], expected, "bpp={bpp} x={x} y={y} b={b}");
                    }
                }
            }
        }
    }

    #[test]
    fn packed_fills_match_scalar_reference_with_padding_and_unaligned_base() {
        for bpp in [8u8, 15, 16, 24, 32] {
            let bytes = usize::from(bpp).div_ceil(8);
            for pad in [0usize, 1, 2, 3, 7] {
                for offset in 0..4usize {
                    for (x, y, w, h) in [(0,0,11,7), (1,1,9,5), (2,2,1,1), (0,3,11,1), (3,0,7,7)] {
                        let mut mode = test_mode(11, 7, bpp);
                        mode.pitch += pad as u32;
                        mode.lfb_size = mode.pitch * u32::from(mode.height);
                        let pitch = mode.pitch as usize;
                        let size = mode.lfb_size as usize;
                        let mut fb = vec![0xA5; offset + size + 16];
                        let mut expected = fb.clone();
                        let color = 0x8123_4567u32;
                        for row in y..y+h {
                            for col in x..x+w {
                                let pos = offset + row * pitch + col * bytes;
                                expected[pos..pos+bytes].copy_from_slice(&color.to_le_bytes()[..bytes]);
                            }
                        }
                        let req = VbeFillReq { x:x as u16, y:y as u16, w:w as u16, h:h as u16, color, rop:VBE_ROP_PATCOPY };
                        assert_eq!(sw_fill_rect(&mut fb[offset..offset+size], &mode, &req), Ok(()));
                        assert_eq!(fb, expected, "bpp={bpp} pad={pad} base={offset} rect={x},{y},{w},{h}");
                    }
                }
            }
        }
    }

    #[test]
    fn bit_blt_overlapping_all_directions() {
        let mode = test_mode(16, 16, 32);
        let pitch = mode.pitch as usize;

        // Fill a 4x4 pattern at (4, 4) with unique pixel values.
        let make_fb = || {
            let mut fb = vec![0u8; mode.lfb_size as usize];
            for y in 4..8usize {
                for x in 4..8usize {
                    let off = y * pitch + x * 4;
                    let val = ((y as u32) << 8) | (x as u32);
                    fb[off..off + 4].copy_from_slice(&val.to_le_bytes());
                }
            }
            fb
        };

        // Test all 4 overlapping shifts: right, left, down, up, plus diagonal down-right.
        for &(dx, dy) in &[(6u16, 4u16), (2, 4), (4, 6), (4, 2), (6, 6)] {
            let mut fb = make_fb();
            let req = VbeBlitReq {
                src_x: 4,
                src_y: 4,
                dst_x: dx,
                dst_y: dy,
                w: 4,
                h: 4,
                rop: VBE_ROP_SRCCOPY,
            };
            assert_eq!(sw_bit_blt(&mut fb, &mode, &req), Ok(()));
            for ry in 0..4usize {
                for rx in 0..4usize {
                    let off = (dy as usize + ry) * pitch + (dx as usize + rx) * 4;
                    let got = u32::from_le_bytes(fb[off..off + 4].try_into().unwrap());
                    let expected = (((4 + ry) as u32) << 8) | ((4 + rx) as u32);
                    assert_eq!(got, expected, "shift=({dx},{dy}) rx={rx} ry={ry}");
                }
            }
        }
    }

    #[test]
    fn blit_matches_snapshot_with_padding_and_odd_offsets() {
        for bpp in [8u8, 15, 16, 24, 32] {
            let bytes = usize::from(bpp).div_ceil(8);
            for padding in [0usize, 1, 3, 8] {
                let mut mode = test_mode(9, 7, bpp);
                mode.pitch += padding as u32;
                mode.lfb_size = mode.pitch * u32::from(mode.height);
                let pitch = mode.pitch as usize;
                for (sx, sy, dx, dy, w, h) in [
                    (0, 0, 0, 1, 9, 6), (0, 1, 0, 0, 9, 6),
                    (1, 1, 2, 1, 6, 4), (2, 1, 1, 1, 6, 4),
                    (1, 1, 2, 2, 6, 4), (2, 2, 1, 1, 6, 4),
                ] {
                    let mut fb: Vec<u8> = (0..mode.lfb_size as usize + 16)
                        .map(|i| (i.wrapping_mul(73) ^ (i >> 3)) as u8).collect();
                    let before = fb.clone();
                    let mut expected = before.clone();
                    for row in 0..h {
                        let src = (sy + row) * pitch + sx * bytes;
                        let dst = (dy + row) * pitch + dx * bytes;
                        expected[dst..dst + w * bytes]
                            .copy_from_slice(&before[src..src + w * bytes]);
                    }
                    let req = VbeBlitReq {
                        src_x: sx as u16, src_y: sy as u16,
                        dst_x: dx as u16, dst_y: dy as u16,
                        w: w as u16, h: h as u16, rop: VBE_ROP_SRCCOPY,
                    };
                    assert_eq!(sw_bit_blt(&mut fb, &mode, &req), Ok(()));
                    assert_eq!(fb, expected, "bpp={bpp} padding={padding} shift=({sx},{sy})->({dx},{dy})");
                }
            }
        }
    }

    #[test]
    fn upload_preserves_padding_neighbors_and_guards() {
        for bpp in [8u8,15,16,24,32] {
            let bytes = usize::from(bpp).div_ceil(8);
            for pad in [0usize,1,3,7] {
                for align in 0..4usize {
                    let mut mode = test_mode(11,7,bpp);
                    mode.pitch += pad as u32;
                    mode.lfb_size = mode.pitch * u32::from(mode.height);
                    let n = mode.lfb_size as usize;
                    let pitch = mode.pitch as usize;
                    let mut fb = vec![0xA5; align+n+16];
                    let mut expected = fb.clone();
                    let row = 7*bytes;
                    let src: Vec<u8> = (0..row*5).map(|i| (i*73+11) as u8).collect();
                    let req = VbeUploadReq { x:2,y:1,w:7,h:5,payload_bytes:src.len() as u32,reserved:0 };
                    for y in 0..5 {
                        let pos = align+(y+1)*pitch+2*bytes;
                        expected[pos..pos+row].copy_from_slice(&src[y*row..(y+1)*row]);
                    }
                    assert_eq!(sw_upload(&mut fb[align..align+n],&mode,&req,&src),Ok(()));
                    assert_eq!(fb,expected);
                    let before=fb.clone();
                    assert_eq!(sw_upload(&mut fb[align..align+n],&mode,&req,&src[..src.len()-1]),Err(VBE_ERR_INVALID_RECT));
                    assert_eq!(fb,before);
                }
            }
        }
    }

    #[test]
    fn rejects_out_of_bounds_and_allows_empty_rects() {
        let mode = test_mode(8, 8, 16);
        let mut fb = vec![0u8; mode.lfb_size as usize];
        let empty = VbeFillReq {
            x: 8,
            y: 8,
            w: 0,
            h: 0,
            color: 0xFFFF,
            rop: 0,
        };
        assert_eq!(sw_fill_rect(&mut fb, &mode, &empty), Ok(()));

        let oob = VbeFillReq {
            x: 7,
            y: 0,
            w: 2,
            h: 1,
            color: 0xFFFF,
            rop: 0,
        };
        assert_eq!(sw_fill_rect(&mut fb, &mode, &oob), Err(VBE_ERR_INVALID_RECT));

        let oob_blit = VbeBlitReq {
            src_x: 0,
            src_y: 0,
            dst_x: 7,
            dst_y: 0,
            w: 2,
            h: 1,
            rop: 0,
        };
        assert_eq!(
            sw_bit_blt(&mut fb, &mode, &oob_blit),
            Err(VBE_ERR_INVALID_RECT)
        );
    }
}
