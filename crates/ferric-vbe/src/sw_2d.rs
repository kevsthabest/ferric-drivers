//! Clean software Linear Framebuffer (LFB) 2D engine.
//!
//! Pure `#![no_std]` Rust, strictly 386-safe, zero panics on invalid input,
//! supporting 8bpp, 15bpp, 16bpp, 24bpp, and 32bpp packed-pixel formats and
//! overlap-safe screen-to-screen `BitBlt`.

use abi::vbe_abi::{
    VBE_ERR_INVALID_MODE, VBE_ERR_INVALID_RECT, VBE_ERR_UNSUPPORTED, VBE_OK, VBE_ROP_PATCOPY,
    VBE_ROP_SRCCOPY, VbeBlitReq, VbeFillReq, VbeModeDesc, VbeUploadReq,
};

/// Fill a rectangle `[x, x+w) x [y, y+h)` in `lfb` with a native-format `color`.
pub fn sw_fill_rect(lfb: &mut [u8], mode: &VbeModeDesc, req: &VbeFillReq) -> Result<(), u32> {
    let bytes_pp = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)? as usize;
    req.validate_bounds(mode)?;
    if req.w == 0 || req.h == 0 {
        return Ok(());
    }
    if req.rop != 0 && req.rop != VBE_ROP_PATCOPY && req.rop != VBE_ROP_SRCCOPY {
        return Err(VBE_ERR_UNSUPPORTED);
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
pub fn sw_bit_blt(lfb: &mut [u8], mode: &VbeModeDesc, req: &VbeBlitReq) -> Result<(), u32> {
    let bytes_pp = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)? as usize;
    req.validate_bounds(mode)?;
    if req.w == 0 || req.h == 0 || (req.src_x == req.dst_x && req.src_y == req.dst_y) {
        return Ok(());
    }

    if req.rop != 0 && req.rop != VBE_ROP_SRCCOPY {
        return Err(VBE_ERR_UNSUPPORTED);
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
    fn unsupported_rops_leave_framebuffer_unchanged() {
        let mode = test_mode(16, 16, 32);
        let mut fb = vec![0x5Au8; mode.lfb_size as usize];
        let before = fb.clone();
        let fill = VbeFillReq {
            x: 1,
            y: 1,
            w: 4,
            h: 4,
            color: 0,
            rop: 0x66,
        };
        let blit = VbeBlitReq {
            src_x: 1,
            src_y: 1,
            dst_x: 2,
            dst_y: 2,
            w: 4,
            h: 4,
            rop: 0x66,
        };
        assert_eq!(sw_fill_rect(&mut fb, &mode, &fill), Err(VBE_ERR_UNSUPPORTED));
        assert_eq!(sw_bit_blt(&mut fb, &mode, &blit), Err(VBE_ERR_UNSUPPORTED));
        assert_eq!(fb, before);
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
