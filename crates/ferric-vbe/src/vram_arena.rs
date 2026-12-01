//! Off-screen VRAM bookkeeping, independent of physical mapping.
//! A caller must establish an exclusive, verified aperture before constructing
//! an arena. BIOS total-memory size alone is NOT proof of usable off-screen VRAM.
use abi::vbe_abi::{VBE_ERR_INVALID_RECT, VBE_ERR_INVALID_MODE, VBE_ERR_MAP_FAILED, VBE_ERR_NO_SURFACE_SPACE, VBE_ERR_STALE_HANDLE, VBE_ERR_UNSUPPORTED};

pub const MAX_SURFACES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceHandle { slot: u8, serial: u32 }

impl SurfaceHandle {
    /// Pack into the opaque ABI `u64`: slot in the low byte, serial
    /// above it. Serials start at 1 and never reset, so handle 0 is
    /// never issued and stays the CreateSurface failure sentinel.
    pub const fn to_abi(self) -> u64 {
        (self.slot as u64) | ((self.serial as u64) << 8)
    }

    /// Unpack an ABI handle. This performs no validation: a forged
    /// or stale packing simply fails the arena's serial check when
    /// it is used, which is what makes the handle safe to accept
    /// from untrusted callers.
    pub const fn from_abi(raw: u64) -> Self {
        Self { slot: (raw & 0xFF) as u8, serial: ((raw >> 8) & 0xFFFF_FFFF) as u32 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface { pub offset: u32, pub length: u32, pub pitch: u32, pub width: u16, pub height: u16, pub pixel_bytes: u8 }

#[derive(Clone, Copy)]
struct Slot { serial: u32, surface: Option<Surface> }
const EMPTY: Slot = Slot { serial: 0, surface: None };

pub struct VramArena {
    start: u32,
    end: u32,
    serial: u32,
    slots: [Slot; MAX_SURFACES],
    /// Driver-owned region held for the hardware cursor image, at
    /// the tail of the flip-page pool just below the configured
    /// range. It is deliberately not a slot: client surfaces can
    /// neither allocate over it nor exhaust it, so a client that
    /// fills the whole table still cannot starve the cursor. Its
    /// offset never crosses the ABI — protection is by
    /// non-disclosure, matching the no-owner-token model the
    /// surface ops already use.
    reserved: Option<Surface>,
}

impl VramArena {
    pub const fn new() -> Self { Self { start: 0, end: 0, serial: 0, slots: [EMPTY; MAX_SURFACES], reserved: None } }

    /// The validation half of [`VramArena::configure`], split out so
    /// a caller can learn whether a reconfigure would succeed before
    /// committing to side effects that must precede it (the cursor
    /// session's register restore has to happen before the arena it
    /// lives in is invalidated, but only for a configure that will
    /// actually take effect).
    pub fn validate_configure(&self, scanout_end: u32, offscreen_start: u32, offscreen_bytes: u32, verified_end: u32) -> Result<(),u32> {
        let end = offscreen_start.checked_add(offscreen_bytes).ok_or(VBE_ERR_INVALID_MODE)?;
        if offscreen_bytes == 0 || offscreen_start < scanout_end || end > verified_end {
            return Err(VBE_ERR_INVALID_MODE);
        }
        Ok(())
    }

    /// Reinitialization invalidates every prior handle, even for identical modes.
    /// Region must be outside all scanout pages and fit inside a separately
    /// established mapped/exclusive aperture. Zero size disables allocation.
    pub fn configure(&mut self, scanout_end: u32, offscreen_start: u32, offscreen_bytes: u32, verified_end: u32) -> Result<(),u32> {
        // Validate everything before touching the live arena: a
        // rejected reconfigure must leave existing surfaces and
        // handles intact, because callers probe configurations and
        // an error here is not a request to drop surfaces they are
        // already using.
        self.validate_configure(scanout_end, offscreen_start, offscreen_bytes, verified_end)?;
        self.invalidate();
        self.start = offscreen_start;
        self.end = offscreen_start + offscreen_bytes;
        Ok(())
    }
    pub fn invalidate(&mut self) {
        self.slots = [EMPTY; MAX_SURFACES];
        self.reserved = None;
        self.start = 0;
        self.end = 0;
        // serial never resets, so a prior handle cannot alias a new allocation.
    }

    /// Hold the driver-owned reserved region at the tail of the
    /// flip-page pool: the last `length` bytes below the lower of
    /// the pool's end (`scanout_end`) and `limit`. Called once,
    /// right after a successful configure, before any client
    /// surface exists.
    ///
    /// The pool tail is the source because the configured range
    /// cannot be: configure validates the arena start against the
    /// whole reserved image-page set (a flip can display any
    /// page), so for a mode whose pages fill the aperture the
    /// arena begins above the cursor limit and holds no space
    /// under it — proven on silicon, where every arena offset
    /// that could have held an arena-sourced reservation under
    /// the limit was refused and the accepted top-anchored arena
    /// left the cursor cap bit clear (VCURQ2.LOG, PLAN.md
    /// Phase 3). The pool's last bytes are safe to hold instead:
    /// nothing can display them unless a display-start operation
    /// targets the page containing them, and this driver offers
    /// none — Phase 4 inherits the obligation to refuse such a
    /// target while the reservation is held (PLAN.md Phase 4).
    ///
    /// Fail-closed: a pool too small to hold the whole region
    /// under the limit yields `None` (the arena still serves
    /// surfaces; only the reservation's consumer is unavailable),
    /// as does a `scanout_end` that contradicts the configured
    /// arena. The region never overlaps the arena: configure
    /// proved the arena starts at or after `scanout_end`, and the
    /// region ends at or before it. Re-calling replaces nothing:
    /// an existing reservation is returned as-is.
    pub fn reserve_scanout_tail(&mut self, scanout_end: u32, length: u32, alignment: u32, limit: u32) -> Option<Surface> {
        if let Some(region) = self.reserved {
            return Some(region);
        }
        if !self.is_configured() || length == 0 || alignment == 0 || !alignment.is_power_of_two() {
            return None;
        }
        let end = scanout_end.min(limit);
        // With the scanout_end configure validated against, the
        // region ends at or before the arena start by construction;
        // a caller passing a different value must fail closed
        // rather than carve into client space.
        if end > self.start {
            return None;
        }
        let start = end.checked_sub(length)?;
        // The consumer addresses the region in alignment units, so
        // an unaligned tail is a degenerate pool, not a placement.
        if start % alignment != 0 {
            return None;
        }
        // The reserved block is a raw byte range, not a client
        // surface: its width/pitch describe a linear 1-byte layout
        // purely so the generic upload path can address it.
        let region = Surface {
            offset: start,
            length,
            pitch: length,
            width: length.min(u32::from(u16::MAX)) as u16,
            height: 1,
            pixel_bytes: 1,
        };
        self.reserved = Some(region);
        Some(region)
    }

    /// The driver-owned reserved region, if one is held.
    pub fn reserved_region(&self) -> Option<Surface> {
        self.reserved
    }
    /// Whether a region is currently configured for allocation.
    /// Configuration is per-mode and fail-closed, so this is also
    /// the driver's licence to advertise the surface capability.
    pub fn is_configured(&self) -> bool {
        self.start < self.end
    }
    pub fn allocate(&mut self, width: u16, height: u16, pixel_bytes: u8, alignment: u32) -> Result<SurfaceHandle,u32> {
        if self.start >= self.end || width == 0 || height == 0 || !(1..=4).contains(&pixel_bytes)
            || alignment == 0 || !alignment.is_power_of_two() || alignment > 4096 {
            return Err(VBE_ERR_INVALID_RECT);
        }
        let pitch = u32::from(width).checked_mul(u32::from(pixel_bytes)).ok_or(VBE_ERR_INVALID_RECT)?;
        self.allocate_layout(width,height,pixel_bytes,pitch,alignment)
    }
    /// Allocate complete scanlines with exactly the visible pitch. Such a
    /// cache can later be addressed by the existing hardware BitBLT engine.
    pub fn allocate_scanlines(&mut self, mode: &abi::vbe_abi::VbeModeDesc,
                              width:u16,height:u16)->Result<SurfaceHandle,u32> {
        let bytes=mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)?;
        if self.start>=self.end || width==0 || height==0 || width>mode.width
            || mode.pitch<u32::from(mode.width)*bytes {
            return Err(VBE_ERR_INVALID_RECT);
        }
        self.allocate_layout(width,height,bytes as u8,mode.pitch,mode.pitch)
    }
    fn allocate_layout(&mut self,width:u16,height:u16,pixel_bytes:u8,pitch:u32,alignment:u32)->Result<SurfaceHandle,u32>{
        // A full table and a region with no fitting range are the
        // same client-visible fact — the driver has no room for this
        // surface — so both report NO_SURFACE_SPACE rather than a
        // mapping fault the client cannot act on.
        let slot = self.slots.iter().position(|s| s.surface.is_none()).ok_or(VBE_ERR_NO_SURFACE_SPACE)?;
        let length = pitch.checked_mul(u32::from(height)).ok_or(VBE_ERR_INVALID_RECT)?;
        let mut candidate = self.start;
        loop {
            let remainder=candidate%alignment;
            if remainder!=0 {candidate=candidate.checked_add(alignment-remainder).ok_or(VBE_ERR_NO_SURFACE_SPACE)?;}
            let end = candidate.checked_add(length).ok_or(VBE_ERR_NO_SURFACE_SPACE)?;
            if end > self.end { return Err(VBE_ERR_NO_SURFACE_SPACE); }
            let mut next = candidate;
            // The reserved region is occupied space like any live
            // surface: client allocations step over it, never into it.
            let occupied = self.slots.iter().filter_map(|s| s.surface).chain(self.reserved);
            for entry in occupied {
                let entry_end = entry.offset + entry.length;
                if candidate < entry_end && entry.offset < end {
                    next = next.max(entry_end);
                }
            }
            if next == candidate { break; }
            candidate = next;
        }
        let serial = self.serial.checked_add(1).ok_or(VBE_ERR_UNSUPPORTED)?;
        self.serial = serial;
        self.slots[slot] = Slot { serial, surface: Some(Surface { offset: candidate, length, pitch, width, height, pixel_bytes }) };
        Ok(SurfaceHandle { slot: slot as u8, serial })
    }
    pub fn get(&self, h: SurfaceHandle) -> Result<Surface,u32> {
        // Every way a handle can fail to name a live surface —
        // slot out of range, serial mismatch, slot empty — is the
        // one client-visible fact STALE_HANDLE, kept distinct from
        // INVALID_RECT so a dead handle is never mistaken for a
        // bad rectangle in a log.
        let slot = self.slots.get(h.slot as usize).ok_or(VBE_ERR_STALE_HANDLE)?;
        if slot.serial != h.serial { return Err(VBE_ERR_STALE_HANDLE); }
        slot.surface.ok_or(VBE_ERR_STALE_HANDLE)
    }
    pub fn free(&mut self, h: SurfaceHandle) -> Result<(),u32> {
        self.get(h)?;
        self.slots[h.slot as usize].surface = None;
        Ok(())
    }
    /// Construct a screen-to-screen request over a bounded virtual height.
    /// The caller must have established a hardware-readable aperture,
    /// native-format equivalence, exclusive ownership and an idle engine.
    /// This does not issue any hardware command.
    pub fn gpu_blit_plan(&self,h:SurfaceHandle,mode:&abi::vbe_abi::VbeModeDesc,
                         req:&abi::vbe_abi::VbeBlitReq)->Result<(abi::vbe_abi::VbeModeDesc,abi::vbe_abi::VbeBlitReq),u32>{
        let s=self.get(h)?;
        let bytes=mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)?;
        if mode.pitch==0 || s.pitch!=mode.pitch || s.offset%mode.pitch!=0
            || bytes!=u32::from(s.pixel_bytes) || s.offset/mode.pitch<u32::from(mode.height)
            || req.w==0 || req.h==0
            || u32::from(req.src_x)+u32::from(req.w)>u32::from(s.width)
            || u32::from(req.src_y)+u32::from(req.h)>u32::from(s.height)
            || u32::from(req.dst_x)+u32::from(req.w)>u32::from(mode.width)
            || u32::from(req.dst_y)+u32::from(req.h)>u32::from(mode.height)
            // Since ABI v1.4 the blit rop field carries the full
            // ROP3 byte (0 = SRCCOPY shorthand); only a field
            // that is not a byte at all is refused here — the GE
            // path below programs the byte like any other blit.
            || req.rop>0xFF {
            return Err(VBE_ERR_INVALID_RECT);
        }
        let end=s.offset+s.length;
        let rows=end/mode.pitch;
        if rows>4096 || end>self.end {return Err(VBE_ERR_UNSUPPORTED);}
        let virtual_mode=abi::vbe_abi::VbeModeDesc {height:rows as u16,lfb_size:end,..*mode};
        virtual_mode.validate()?;
        let translated=abi::vbe_abi::VbeBlitReq {src_y:(s.offset/mode.pitch+u32::from(req.src_y)) as u16,..*req};
        translated.validate_bounds(&virtual_mode)?;
        Ok((virtual_mode,translated))
    }

    /// Copy an offscreen cached rectangle to the visible framebuffer.
    /// CPU fallback: no hardware register or DMA assumptions. Same packed
    /// pixel format on both surfaces. The arena must have been configured
    /// beyond all scanout storage.
    pub fn blit_to_visible(&self, h: SurfaceHandle, mapped: &mut [u8],
                           mode: &abi::vbe_abi::VbeModeDesc,
                           req: &abi::vbe_abi::VbeBlitReq) -> Result<(),u32> {
        let surface = self.get(h)?;
        let bytes = mode.bytes_per_pixel().ok_or(VBE_ERR_INVALID_MODE)?;
        if bytes != u32::from(surface.pixel_bytes)
            || req.w == 0 || req.h == 0
            || req.rop > 0xFF
            || u32::from(req.src_x)+u32::from(req.w)>u32::from(surface.width)
            || u32::from(req.src_y)+u32::from(req.h)>u32::from(surface.height)
            || u32::from(req.dst_x)+u32::from(req.w)>u32::from(mode.width)
            || u32::from(req.dst_y)+u32::from(req.h)>u32::from(mode.height) {
            return Err(VBE_ERR_INVALID_RECT);
        }
        let visible = mode.pitch.checked_mul(u32::from(mode.height)).ok_or(VBE_ERR_INVALID_MODE)?;
        if mode.pitch < u32::from(mode.width)*bytes || visible > self.start
            || visible as usize > mapped.len() || (surface.offset+surface.length) as usize > mapped.len() {
            return Err(VBE_ERR_MAP_FAILED);
        }
        let (screen, offscreen) = mapped.split_at_mut(visible as usize);
        let base = (surface.offset-visible) as usize;
        let row = usize::from(req.w)*bytes as usize;
        // The gate above leaves only byte-valued rop fields, so
        // this resolution cannot fail; SRCCOPY keeps the plain
        // byte copy, every other byte evaluates per pixel with
        // the software engine's reference (P = all-ones, the
        // ABI's blit convention). Source and destination live in
        // disjoint slices by construction, so no overlap order
        // needs preserving here.
        let rop = crate::sw_2d::rop3_effective(req.rop, abi::vbe_abi::VBE_ROP_SRCCOPY as u8)
            .ok_or(VBE_ERR_INVALID_RECT)?;
        if rop == abi::vbe_abi::VBE_ROP_SRCCOPY as u8 {
            for y in 0..usize::from(req.h) {
                let src = base+(usize::from(req.src_y)+y)*surface.pitch as usize+usize::from(req.src_x)*bytes as usize;
                let dst = (usize::from(req.dst_y)+y)*mode.pitch as usize+usize::from(req.dst_x)*bytes as usize;
                for (out,input) in screen[dst..dst+row].iter_mut().zip(&offscreen[src..src+row]) {
                    unsafe { core::ptr::write_volatile(out,*input); }
                }
            }
            return Ok(());
        }
        let mask = crate::sw_2d::pixel_mask(bytes as usize);
        let bpp = bytes as usize;
        for y in 0..usize::from(req.h) {
            for x in 0..usize::from(req.w) {
                let src = base+(usize::from(req.src_y)+y)*surface.pitch as usize+(usize::from(req.src_x)+x)*bpp;
                let dst = (usize::from(req.dst_y)+y)*mode.pitch as usize+(usize::from(req.dst_x)+x)*bpp;
                let s = crate::sw_2d::load_pixel(&offscreen[src..src+bpp]);
                let d = crate::sw_2d::load_pixel(&screen[dst..dst+bpp]);
                crate::sw_2d::store_pixel(&mut screen[dst..dst+bpp], crate::sw_2d::rop3_apply(rop, mask, s, d, mask));
            }
        }
        Ok(())
    }

    /// Write a complete byte range into an explicitly named region
    /// of the arena — the reserved region's upload path, for driver
    /// consumers whose backing never becomes a client handle. The
    /// payload must cover the region exactly. CPU stores only:
    /// caller must synchronize any GPU use first.
    pub fn upload_to(&self, region: &Surface, mapped: &mut [u8], pixels: &[u8]) -> Result<(),u32> {
        if pixels.len() != region.length as usize {
            return Err(VBE_ERR_INVALID_RECT);
        }
        let dst = mapped
            .get_mut(region.offset as usize..(region.offset + region.length) as usize)
            .ok_or(VBE_ERR_MAP_FAILED)?;
        for (out, input) in dst.iter_mut().zip(pixels.iter()) {
            // SAFETY: iterator produces a valid unique byte in mapped storage.
            unsafe { core::ptr::write_volatile(out, *input); }
        }
        Ok(())
    }

    /// Write a complete packed surface within an existing verified mapping.
    /// CPU stores only: caller must synchronize any GPU use first.
    pub fn upload(&self, h: SurfaceHandle, mapped: &mut [u8], pixels: &[u8]) -> Result<(),u32> {
        let s = self.get(h)?;
        self.upload_rect(h, mapped, 0, 0, s.width, s.height, pixels)
    }

    /// Write a packed rectangle into an existing surface within a
    /// verified mapping. The payload is tightly packed rows of
    /// `w * pixel_bytes`; the surface's own pitch governs placement,
    /// so pitch padding inside the surface is preserved. Validation
    /// completes before any write, so a rejected upload changes
    /// nothing. CPU stores only: caller must synchronize any GPU
    /// use first.
    pub fn upload_rect(&self, h: SurfaceHandle, mapped: &mut [u8],
                       x: u16, y: u16, w: u16, height: u16,
                       pixels: &[u8]) -> Result<(),u32> {
        let s = self.get(h)?;
        if w == 0 || height == 0
            || u32::from(x) + u32::from(w) > u32::from(s.width)
            || u32::from(y) + u32::from(height) > u32::from(s.height) {
            return Err(VBE_ERR_INVALID_RECT);
        }
        let row = usize::from(w) * usize::from(s.pixel_bytes);
        if pixels.len() != row * usize::from(height) { return Err(VBE_ERR_INVALID_RECT); }
        let dst = mapped.get_mut(s.offset as usize..(s.offset+s.length) as usize).ok_or(VBE_ERR_MAP_FAILED)?;
        let bpp = usize::from(s.pixel_bytes);
        for i in 0..usize::from(height) {
            let start = (usize::from(y) + i) * s.pitch as usize + usize::from(x) * bpp;
            for (out, input) in dst[start..start + row].iter_mut().zip(&pixels[i * row..(i + 1) * row]) {
                // SAFETY: iterator produces a valid unique byte in mapped storage.
                unsafe { core::ptr::write_volatile(out, *input); }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unproven_or_overlapping_region_and_stale_handles() {
        let mut a = VramArena::new();
        assert!(a.configure(1024, 512, 1024, 4096).is_err());
        assert!(a.configure(1024, 1024, 4096, 4096).is_err());
        assert!(a.configure(1024, u32::MAX-8, 16, u32::MAX).is_err());
        assert!(a.allocate(4,4,2,4).is_err());
        a.configure(1024, 1024, 3072, 4096).unwrap();
        let first = a.allocate(16,16,4,1024).unwrap();
        let second = a.allocate(16,16,4,1024).unwrap();
        assert_eq!(a.get(first).unwrap().offset,1024);
        assert_eq!(a.get(second).unwrap().offset,2048);
        assert!(a.allocate(64,64,4,1).is_err());
        a.free(first).unwrap();
        let third=a.allocate(16,16,4,1024).unwrap();
        assert_eq!(a.get(third).unwrap().offset,1024);
        assert!(a.get(first).is_err());
        a.invalidate();
        a.configure(1024,1024,3072,4096).unwrap();
        let fourth=a.allocate(16,16,4,1024).unwrap();
        assert!(a.get(third).is_err());
        assert_ne!(third,fourth);
    }
    #[test]
    fn rejected_reconfigure_preserves_existing_surfaces() {
        let mut a = VramArena::new();
        a.configure(1024, 1024, 3072, 4096).unwrap();
        let h = a.allocate(16, 16, 4, 1024).unwrap();
        let before = a.get(h).unwrap();
        // Each of these is invalid for a different reason (start
        // inside scanout, zero size, end past the verified aperture)
        // and none of them may disturb the live arena.
        assert!(a.configure(1024, 512, 1024, 4096).is_err());
        assert!(a.configure(1024, 1024, 0, 4096).is_err());
        assert!(a.configure(1024, 1024, 4096, 4096).is_err());
        assert_eq!(a.get(h).unwrap(), before);
    }
    #[test]
    fn allocation_upload_preserves_neighbors() {
        let mut a=VramArena::new();
        a.configure(1024,1024,3072,4096).unwrap();
        let h=a.allocate(7,5,3,4).unwrap();
        let s=a.get(h).unwrap();
        let mut fb=vec![0xA5;4096];
        let data=vec![0x42;s.length as usize];
        a.upload(h,&mut fb,&data).unwrap();
        assert!(fb[..s.offset as usize].iter().all(|v| *v==0xA5));
        assert_eq!(&fb[s.offset as usize..(s.offset+s.length) as usize],data.as_slice());
        assert!(fb[(s.offset+s.length) as usize..].iter().all(|v| *v==0xA5));
        let before=fb.clone();
        assert!(a.upload(h,&mut fb,&data[..data.len()-1]).is_err());
        assert_eq!(fb,before);
    }
    #[test]
    fn cached_blit_preserves_visible_padding_and_source() {
        let mut a=VramArena::new();
        a.configure(1024,1024,3072,4096).unwrap();
        let h=a.allocate(8,4,2,16).unwrap();
        let mut fb=vec![0xA5;4096];
        let data:Vec<u8>=(0..64).map(|i|i as u8).collect();
        a.upload(h,&mut fb,&data).unwrap();
        let mode=abi::vbe_abi::VbeModeDesc {
            width:16,height:16,pitch:40,bpp:16,red_shift:11,green_shift:5,blue_shift:0,
            lfb_phys:0xFC000000,lfb_size:640,mode_num:0,reserved:0
        };
        let req=abi::vbe_abi::VbeBlitReq {src_x:1,src_y:1,dst_x:3,dst_y:4,w:5,h:2,rop:0xCC};
        let mut expected=fb.clone();
        for i in 0..2 {
            expected[(4+i)*40+6..(4+i)*40+16].copy_from_slice(&data[(1+i)*16+2..(1+i)*16+12]);
        }
        a.blit_to_visible(h,&mut fb,&mode,&req).unwrap();
        assert_eq!(fb,expected);
        let bad=abi::vbe_abi::VbeBlitReq {dst_x:15,..req};
        assert!(a.blit_to_visible(h,&mut fb,&mode,&bad).is_err());
        assert_eq!(fb,expected);
    }
    #[test]
    fn scanline_cache_preserves_padding_and_translates_gpu_coordinates() {
        let mode=abi::vbe_abi::VbeModeDesc {
            width:800,height:600,pitch:1600,bpp:16,red_shift:11,green_shift:5,blue_shift:0,
            lfb_phys:0xFC000000,lfb_size:960000,mode_num:0,reserved:0
        };
        let mut a=VramArena::new();
        a.configure(960000,960100,100000,1100000).unwrap();
        let h=a.allocate_scanlines(&mode,32,8).unwrap();
        let s=a.get(h).unwrap();
        assert_eq!(s.offset,961600);
        assert_eq!(s.pitch,1600);
        let mut fb=vec![0xA5;1100000];
        let data=vec![0x42;32*8*2];
        a.upload(h,&mut fb,&data).unwrap();
        for y in 0..8 {
            let start=s.offset as usize+y*1600;
            assert!(fb[start..start+64].iter().all(|v|*v==0x42));
            assert!(fb[start+64..start+1600].iter().all(|v|*v==0xA5));
        }
        let req=abi::vbe_abi::VbeBlitReq {src_x:1,src_y:2,dst_x:3,dst_y:4,w:8,h:4,rop:0xCC};
        let (virtual_mode,translated)=a.gpu_blit_plan(h,&mode,&req).unwrap();
        assert_eq!(translated.src_y,603);
        assert_eq!(virtual_mode.height,609);
        assert_eq!(virtual_mode.pitch,mode.pitch);
        assert!(a.gpu_blit_plan(h,&mode,&abi::vbe_abi::VbeBlitReq {dst_y:599,..req}).is_err());
    }
    #[test]
    fn slot_exhaustion_and_alignment() {
        let mut a=VramArena::new();
        a.configure(1,7,4096,8192).unwrap();
        for _ in 0..MAX_SURFACES {
            let h=a.allocate(1,1,1,64).unwrap();
            assert_eq!(a.get(h).unwrap().offset%64,0);
        }
        assert!(a.allocate(1,1,1,64).is_err());
    }
    #[test]
    fn dead_handles_report_stale_handle_not_invalid_rect() {
        let mut a = VramArena::new();
        a.configure(1024, 1024, 3072, 4096).unwrap();
        let h = a.allocate(16, 16, 4, 1024).unwrap();
        a.free(h).unwrap();
        // Destroyed, never-issued, and out-of-range handles are all
        // the same client-visible fact, and distinct from a bad
        // rectangle: a double-destroy is a stale handle, not a
        // special case.
        assert_eq!(a.get(h), Err(VBE_ERR_STALE_HANDLE));
        assert_eq!(a.free(h), Err(VBE_ERR_STALE_HANDLE));
        let forged = SurfaceHandle::from_abi((999u64 << 8) | 0);
        assert_eq!(a.get(forged), Err(VBE_ERR_STALE_HANDLE));
        let out_of_range = SurfaceHandle::from_abi((1u64 << 8) | 200);
        assert_eq!(a.get(out_of_range), Err(VBE_ERR_STALE_HANDLE));
        // Handle 0 is the failure sentinel and is never live.
        assert_eq!(a.get(SurfaceHandle::from_abi(0)), Err(VBE_ERR_STALE_HANDLE));
        // Invalidation kills handles the same way destruction does.
        let live = a.allocate(16, 16, 4, 1024).unwrap();
        a.invalidate();
        assert_eq!(a.get(live), Err(VBE_ERR_STALE_HANDLE));
        assert!(!a.is_configured());
    }
    #[test]
    fn exhaustion_reports_no_surface_space() {
        // Table exhaustion: the 17th surface fails even though the
        // region still has room.
        let mut a = VramArena::new();
        a.configure(0, 0, 1 << 20, 1 << 20).unwrap();
        for _ in 0..MAX_SURFACES {
            a.allocate(1, 1, 1, 1).unwrap();
        }
        assert_eq!(a.allocate(1, 1, 1, 1), Err(VBE_ERR_NO_SURFACE_SPACE));
        // Space exhaustion: a free slot exists but no range fits.
        let mut b = VramArena::new();
        b.configure(1024, 1024, 1024, 2048).unwrap();
        b.allocate(16, 16, 4, 4).unwrap();
        assert_eq!(b.allocate(16, 16, 4, 4), Err(VBE_ERR_NO_SURFACE_SPACE));
    }
    #[test]
    fn first_fit_reuses_fragment_holes_in_order() {
        let mut a = VramArena::new();
        a.configure(0, 0, 8192, 8192).unwrap();
        let ha = a.allocate(16, 16, 4, 4).unwrap();
        let hb = a.allocate(16, 16, 4, 4).unwrap();
        let hc = a.allocate(16, 16, 4, 4).unwrap();
        assert_eq!(a.get(ha).unwrap().offset, 0);
        assert_eq!(a.get(hb).unwrap().offset, 1024);
        assert_eq!(a.get(hc).unwrap().offset, 2048);
        a.free(hb).unwrap();
        // A small surface fits the hole and takes its start...
        let small = a.allocate(8, 8, 4, 4).unwrap();
        assert_eq!(a.get(small).unwrap().offset, 1024);
        // ...but a full-size one no longer fits what remains of the
        // hole (768 bytes), so first-fit moves past hc instead of
        // compacting or splitting the difference.
        let big = a.allocate(16, 16, 4, 4).unwrap();
        assert_eq!(a.get(big).unwrap().offset, 3072);
        // The neighbours were never disturbed.
        assert_eq!(a.get(ha).unwrap().offset, 0);
        assert_eq!(a.get(hc).unwrap().offset, 2048);
    }
    #[test]
    fn upload_rect_writes_only_the_rectangle() {
        let mut a = VramArena::new();
        a.configure(1024, 1024, 3072, 4096).unwrap();
        // Pitch-matched layout: pitch 16 for 8px at 2bpp.
        let h = a.allocate(8, 4, 2, 16).unwrap();
        let s = a.get(h).unwrap();
        let mut fb = vec![0xA5; 4096];
        let data: Vec<u8> = (0..16).map(|i| i as u8).collect();
        a.upload_rect(h, &mut fb, 2, 1, 4, 2, &data).unwrap();
        let mut expected = vec![0xA5; 4096];
        for row in 0..2 {
            let start = s.offset as usize + (1 + row) * 16 + 2 * 2;
            expected[start..start + 8].copy_from_slice(&data[row * 8..(row + 1) * 8]);
        }
        assert_eq!(fb, expected);
        // Out-of-surface rectangles and short payloads write nothing.
        let before = fb.clone();
        assert_eq!(a.upload_rect(h, &mut fb, 5, 1, 4, 2, &data), Err(VBE_ERR_INVALID_RECT));
        assert_eq!(a.upload_rect(h, &mut fb, 2, 1, 4, 2, &data[..15]), Err(VBE_ERR_INVALID_RECT));
        assert_eq!(fb, before);
        // A dead handle is reported before any payload is touched.
        a.free(h).unwrap();
        assert_eq!(a.upload_rect(h, &mut fb, 0, 0, 4, 2, &data), Err(VBE_ERR_STALE_HANDLE));
        assert_eq!(fb, before);
    }
    #[test]
    fn validate_configure_agrees_with_configure() {
        let mut a = VramArena::new();
        // Every rejection configure produces is predicted by the
        // split validation, and every acceptance configures.
        for (scanout, start, bytes, verified) in [
            (1024, 512, 1024, 4096),
            (1024, 1024, 0, 4096),
            (1024, 1024, 4096, 4096),
            (1024, u32::MAX - 8, 16, u32::MAX),
        ] {
            assert_eq!(
                a.validate_configure(scanout, start, bytes, verified),
                a.configure(scanout, start, bytes, verified)
            );
            assert!(a.validate_configure(scanout, start, bytes, verified).is_err());
        }
        assert_eq!(a.validate_configure(1024, 1024, 3072, 4096), Ok(()));
        assert_eq!(a.configure(1024, 1024, 3072, 4096), Ok(()));
    }

    #[test]
    fn reserved_region_sits_at_the_flip_pool_tail_above_the_limit() {
        // Mode 0x0114 geometry as the silicon ladder measured it:
        // 17 image pages of 962,560 bytes reserve scanout through
        // 16,363,520, and the arena takes the rest of the 16 MiB
        // aperture. The reservation ends at the cursor limit
        // (4 MiB - 4096), not in the arena — the arena holds no
        // space below the limit at all.
        let limit = 4 * 1024 * 1024 - 4096;
        let mut a = VramArena::new();
        a.configure(16_363_520, 16_363_520, 413_696, 16_777_216).unwrap();
        let region = a.reserve_scanout_tail(16_363_520, 1024, 1024, limit).unwrap();
        assert_eq!(region.offset, limit - 1024);
        assert_eq!(region.length, 1024);
        assert_eq!(region.offset + region.length, limit);
        assert_eq!(a.reserved_region(), Some(region));
        // Re-calling is a no-op: the same region comes back.
        assert_eq!(a.reserve_scanout_tail(16_363_520, 1024, 1024, limit), Some(region));
        // The reservation never overlaps the client arena...
        assert!(region.offset + region.length <= 16_363_520);
        // ...and client allocations are unaffected by it: first-fit
        // still starts at the arena start.
        let h = a.allocate(16, 16, 4, 1024).unwrap();
        let s = a.get(h).unwrap();
        assert_eq!(s.offset, 16_363_520);
        assert!(s.offset >= region.offset + region.length);
        // Invalidating releases the claim on the pool tail.
        a.invalidate();
        assert_eq!(a.reserved_region(), None);
    }

    #[test]
    fn reserved_region_sits_at_the_flip_pool_tail_below_the_limit() {
        // A mode whose whole flip pool sits below the cursor
        // limit: the reservation ends at the pool's end — which is
        // the arena start — instead of at the limit.
        let limit = 4 * 1024 * 1024 - 4096;
        let mut a = VramArena::new();
        a.configure(1_925_120, 1_925_120, 1_000_000, 4_194_304).unwrap();
        let region = a.reserve_scanout_tail(1_925_120, 1024, 1024, limit).unwrap();
        assert_eq!(region.offset, 1_925_120 - 1024);
        assert_eq!(region.offset + region.length, 1_925_120);
        // Still no overlap: the region ends exactly where the
        // arena begins, and a client surface lands after it.
        let h = a.allocate(16, 16, 4, 1024).unwrap();
        let s = a.get(h).unwrap();
        assert_eq!(s.offset, 1_925_120);
        assert!(s.offset >= region.offset + region.length);
    }

    #[test]
    fn reserved_region_fails_closed_on_degenerate_pools() {
        let limit = 4 * 1024 * 1024 - 4096;
        // A pool smaller than the region holds nothing...
        let mut a = VramArena::new();
        a.configure(512, 512, 3584, 4096).unwrap();
        assert_eq!(a.reserve_scanout_tail(512, 1024, 1024, limit), None);
        assert_eq!(a.reserved_region(), None);
        // ...and neither does an empty pool.
        let mut b = VramArena::new();
        b.configure(0, 0, 4096, 4096).unwrap();
        assert_eq!(b.reserve_scanout_tail(0, 1024, 1024, limit), None);
        // A pool of exactly the region's size places it at offset 0.
        let mut c = VramArena::new();
        c.configure(1024, 1024, 3072, 4096).unwrap();
        let region = c.reserve_scanout_tail(1024, 1024, 1024, limit).unwrap();
        assert_eq!(region.offset, 0);
        assert_eq!(region.offset + region.length, 1024);
        // A scanout_end that contradicts the configured arena (the
        // region would end inside client space) is refused.
        let mut d = VramArena::new();
        d.configure(1024, 1024, 3072, 4096).unwrap();
        assert_eq!(d.reserve_scanout_tail(2048, 1024, 1024, u32::MAX), None);
        // Unconfigured arenas reserve nothing.
        let mut e = VramArena::new();
        assert_eq!(e.reserve_scanout_tail(4096, 1024, 1024, limit), None);
    }

    #[test]
    fn upload_to_writes_exactly_the_region() {
        let mut a = VramArena::new();
        a.configure(1024, 1024, 3072, 4096).unwrap();
        let region = a.reserve_scanout_tail(1024, 1024, 1024, u32::MAX).unwrap();
        assert_eq!(region.offset, 0);
        let mut fb = vec![0xA5; 4096];
        let data = vec![0x42; 1024];
        a.upload_to(&region, &mut fb, &data).unwrap();
        assert!(fb[..1024].iter().all(|v| *v == 0x42));
        assert!(fb[1024..].iter().all(|v| *v == 0xA5));
        // Wrong-sized payloads and short mappings write nothing.
        let before = fb.clone();
        assert_eq!(a.upload_to(&region, &mut fb, &data[..1023]), Err(VBE_ERR_INVALID_RECT));
        assert_eq!(a.upload_to(&region, &mut fb[..1023], &data), Err(VBE_ERR_MAP_FAILED));
        assert_eq!(fb, before);
    }

    #[test]
    fn handle_abi_packing_roundtrips() {
        let mut a = VramArena::new();
        a.configure(1024, 1024, 3072, 4096).unwrap();
        let h = a.allocate(16, 16, 4, 1024).unwrap();
        let raw = h.to_abi();
        assert_ne!(raw, 0);
        assert_eq!(SurfaceHandle::from_abi(raw), h);
        assert_eq!(a.get(SurfaceHandle::from_abi(raw)).unwrap(), a.get(h).unwrap());
    }
}
