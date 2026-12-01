//! Trident 64x64 two-color hardware cursor session.
//! Register semantics derived from X.Org xf86-video-trident
//! src/trident_dac.c (Trident*Cursor) and qualified on DynaBook
//! silicon (PLAN.md Phase 3): colours are three stored bytes per
//! colour, and CRTC access goes through the legacy I/O ports because
//! the BAR1 MMIO mirror cannot read CRTC state back on the 8820.
//! The image backing is the driver-owned reserved region at the
//! tail of the flip-page pool, held from ConfigureArena time, so
//! acquisition never competes with client surfaces for space.
use crate::trident_2d::VgaPio;
use crate::vram_arena::{Surface, VramArena};
use abi::vbe_abi::{VBE_ERR_BUSY, VBE_ERR_INVALID_RECT, VBE_ERR_NOT_CONFIGURED, VBE_ERR_UNSUPPORTED};

pub const CURSOR_BYTES: usize = 1024;
const CURSOR_CONTROL: u8 = 0x50;
const CURSOR_ENABLE: u8 = 0x80;
const CURSOR_HIDDEN: u8 = 0x41;
const CURSOR_SHOWN: u8 = 0xC1;
const FIRST_REG: u8 = 0x40;
const REG_COUNT: usize = 17;
// Conservative limit for initial qualification, even on later Trident chips.
pub(crate) const CURSOR_LIMIT: u32 = 4 * 1024 * 1024 - 4096;
/// The hardware cursor address registers hold the image offset in
/// 1024-byte units, so the backing region must be 1024-aligned.
pub(crate) const CURSOR_ALIGNMENT: u32 = 1024;

pub trait CursorRegs {
    fn read(&mut self, index: u8) -> u8;
    fn write(&mut self, index: u8, value: u8);
}

// Legacy VGA CRTC I/O ports. These are port numbers, not MMIO offsets:
// the BAR1 mirror spells the same values (XP_MMIO_CRTC_IDX /
// XP_MMIO_CRTC_DATA) in a different address space, and silicon proved
// that space unusable for CRTC reads (index reads returned FF, data
// reads FFFFFFFF, mirrored writes landed garbled — PLAN.md Phase 3).
const CRTC_INDEX_PORT: u16 = 0x3D4;
const CRTC_DATA_PORT: u16 = 0x3D5;

/// Indexed CRTC through the legacy VGA I/O ports. Every access selects
/// its register first, and nothing ever reads the index port back: the
/// session always knows which register it wants, so preserving a
/// caller's index is unnecessary — and an index readback is exactly
/// what the broken MMIO mirror could not provide. Keeping this type
/// free of index reads means the mirror can never be substituted for
/// it by accident.
pub struct LegacyCursorRegs<'a, P: VgaPio>(pub &'a mut P);
impl<P: VgaPio> CursorRegs for LegacyCursorRegs<'_, P> {
    fn read(&mut self, index: u8) -> u8 {
        self.0.outb(CRTC_INDEX_PORT, index);
        self.0.inb(CRTC_DATA_PORT)
    }
    fn write(&mut self, index: u8, value: u8) {
        self.0.outb(CRTC_INDEX_PORT, index);
        self.0.outb(CRTC_DATA_PORT, value);
    }
}

/// Exclusive cursor session state. The session owns no borrows: the
/// caller passes the register bus, the arena and the mapping to each
/// operation, so the provider can store the session beside the very
/// state it operates on. The caller must sync the 2D engine before
/// operations that write VRAM (acquire, set_image). No arbitrary
/// framebuffer offset or raw physical address is accepted — the
/// image lives in the arena's reserved region, whose offset never
/// crosses the ABI.
///
/// The register restore is an explicit [`CursorSession::teardown`],
/// not a Drop: the owner has to control its ordering against arena
/// teardown (restore first, region reuse after), and a drop could
/// run after the arena is already invalidated.
pub struct CursorSession {
    saved: [u8; REG_COUNT],
    surface: Surface,
    width: u16,
    height: u16,
    visible: bool,
    last_x: i32,
    last_y: i32,
}
impl CursorSession {
    /// image is the 1024-byte chipset-native two-color cursor image
    /// (64x64, MSB-first, swapped source/mask, interleaved every 32 bits).
    /// No interpretation of its bitplanes is guessed here.
    pub fn acquire<B: CursorRegs>(bus: &mut B, arena: &VramArena, mapped: &mut [u8],
                   width: u16, height: u16, bpp: u8, image: &[u8]) -> Result<Self,u32> {
        if !matches!(bpp,16|32) || width==0 || height==0 || width>4096 || height>4096 {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        if image.len()!=CURSOR_BYTES { return Err(VBE_ERR_INVALID_RECT); }
        let mut saved=[0u8;REG_COUNT];
        for (i,v) in saved.iter_mut().enumerate() { *v=bus.read(FIRST_REG+i as u8); }
        // Never take over a firmware/previous application's visible cursor.
        if saved[REG_COUNT-1]&CURSOR_ENABLE!=0 { return Err(VBE_ERR_BUSY); }
        // The backing is the driver-owned reservation, held from
        // configure time at the flip-page pool's tail under
        // CURSOR_LIMIT: acquisition cannot fail for space, and no
        // client surface can sit in the region — the arena begins
        // at or after the pool's end.
        let surface=arena.reserved_region().ok_or(VBE_ERR_NOT_CONFIGURED)?;
        if surface.offset >= CURSOR_LIMIT || surface.offset+surface.length > CURSOR_LIMIT {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        // A hidden previous cursor can still have an image worth preserving.
        // Never overwrite the saved cursor's backing region.
        let previous=(u32::from(saved[4]) | (u32::from(saved[5])<<8))*1024;
        if surface.offset < previous+1024 && previous < surface.offset+surface.length {
            return Err(VBE_ERR_BUSY);
        }
        arena.upload_to(&surface,mapped,image)?;
        bus.write(CURSOR_CONTROL,CURSOR_HIDDEN);
        let addr=surface.offset/1024;
        bus.write(0x44,addr as u8);
        bus.write(0x45,(addr>>8) as u8);
        Ok(Self { saved, surface, width, height, visible:false, last_x:0, last_y:0 })
    }
    pub fn set_image<B: CursorRegs>(&mut self,bus:&mut B,arena:&VramArena,mapped:&mut [u8],image:&[u8])->Result<(),u32> {
        if image.len()!=CURSOR_BYTES { return Err(VBE_ERR_INVALID_RECT); }
        bus.write(CURSOR_CONTROL,CURSOR_HIDDEN);
        self.visible=false;
        arena.upload_to(&self.surface,mapped,image)
    }
    pub fn set_colors<B: CursorRegs>(&mut self,bus:&mut B,fg:u32,bg:u32) {
        // Colours are 24-bit: silicon showed the 4th byte of each group
        // (0x4B / 0x4F) stores nothing and does not alias the other
        // slots, so writing it would only pretend a stored byte exists.
        // X.Org writes four bytes because its colour values are 32-bit;
        // its top byte is always zero and lands nowhere. Only the three
        // stored bytes are written here.
        for (i,v) in fg.to_le_bytes().iter().take(3).enumerate(){bus.write(0x48+i as u8,*v);}
        for (i,v) in bg.to_le_bytes().iter().take(3).enumerate(){bus.write(0x4C+i as u8,*v);}
    }
    /// x/y are top-left coordinates after client-side hotspot adjustment.
    /// Completely offscreen positions hide the cursor. Partial negative
    /// coordinates use offsets rather than wrapping to positive positions.
    /// Moving also shows the cursor: position is the show path, and the
    /// position is remembered so [`CursorSession::show`] can re-assert it.
    pub fn position<B: CursorRegs>(&mut self,bus:&mut B,x:i32,y:i32) {
        self.last_x=x;
        self.last_y=y;
        if x<=-64 || y<=-64 || x>=i32::from(self.width) || y>=i32::from(self.height) {
            self.hide(bus); return;
        }
        let px=x.max(0) as u16;
        let py=y.max(0) as u16;
        bus.write(0x46,(-x.min(0)) as u8);
        bus.write(0x47,(-y.min(0)) as u8);
        bus.write(0x40,px as u8);
        bus.write(0x41,(px>>8) as u8 & 0x0F);
        bus.write(0x42,py as u8);
        bus.write(0x43,(py>>8) as u8 & 0x0F);
        bus.write(CURSOR_CONTROL,CURSOR_SHOWN);
        self.visible=true;
    }
    /// Show the cursor at the last position it was moved to
    /// (initially the top-left corner). If that position is fully
    /// offscreen the cursor stays hidden, exactly as the move behaved.
    pub fn show<B: CursorRegs>(&mut self,bus:&mut B) {
        let (x,y)=(self.last_x,self.last_y);
        self.position(bus,x,y);
    }
    pub fn hide<B: CursorRegs>(&mut self,bus:&mut B) {
        bus.write(CURSOR_CONTROL,CURSOR_HIDDEN);
        self.visible=false;
    }
    pub fn is_visible(&self)->bool {self.visible}
    /// The arena offset of the cursor image (the reserved region).
    pub fn image_offset(&self)->u32 {self.surface.offset}
    /// End the session: hide, then restore every saved register in
    /// ascending order, so the control register (0x50, saved last in
    /// the range) is also restored last. The reserved region is NOT
    /// freed here — it is the arena's held reservation, and the
    /// claim on it ends only when the arena itself is invalidated,
    /// which the owner must do after this restore, never before.
    pub fn teardown<B: CursorRegs>(&mut self,bus:&mut B) {
        self.hide(bus);
        for (i,v) in self.saved.iter().enumerate() { bus.write(FIRST_REG+i as u8,*v); }
    }
}

/// Port-level model of the register file silicon actually showed
/// (VBECURP, PLAN.md Phase 3): legacy indexed access is consistent,
/// and the 4th colour slot (0x4B / 0x4F) stores nothing, reads 00,
/// and does not alias the other slots. Index-port reads are counted
/// so tests can prove the session never depends on them. Shared by
/// this module's tests and the provider's dispatch-level tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub(crate) struct SiliconPio {
        pub(crate) index: u8,
        pub(crate) regs: [u8;256],
        pub(crate) writes: Vec<(u16,u8)>,
        pub(crate) index_reads: core::cell::Cell<u32>,
    }
    impl SiliconPio {
        pub(crate) fn new()->Self {Self{index:0,regs:[0;256],writes:vec![],index_reads:core::cell::Cell::new(0)}}
        /// Fold the raw port-write log into (register, value) data writes.
        pub(crate) fn data_writes(&self)->Vec<(u8,u8)> {
            let mut index=0u8;
            let mut out=vec![];
            for &(port,val) in &self.writes {
                if port==CRTC_INDEX_PORT {index=val;}
                else if port==CRTC_DATA_PORT {out.push((index,val));}
            }
            out
        }
    }
    impl VgaPio for SiliconPio {
        fn inb(&self,port:u16)->u8 {
            match port {
                CRTC_INDEX_PORT => {self.index_reads.set(self.index_reads.get()+1); self.index}
                CRTC_DATA_PORT => if matches!(self.index,0x4B|0x4F) {0} else {self.regs[self.index as usize]},
                _ => 0xFF,
            }
        }
        fn outb(&mut self,port:u16,val:u8) {
            self.writes.push((port,val));
            match port {
                CRTC_INDEX_PORT => self.index=val,
                CRTC_DATA_PORT => if !matches!(self.index,0x4B|0x4F) {self.regs[self.index as usize]=val;},
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::test_support::SiliconPio;
    struct Mock { regs:[u8;256], writes:Vec<(u8,u8)> }
    impl CursorRegs for Mock {
        fn read(&mut self,index:u8)->u8 {self.regs[index as usize]}
        fn write(&mut self,index:u8,value:u8){self.regs[index as usize]=value; self.writes.push((index,value));}
    }
    /// Provider-shaped arena: configured, then the cursor region is
    /// reserved exactly as ConfigureArena does on the combined branch.
    /// Scanout is one 4096-byte page, so the reserved region is the
    /// pool tail [3072, 4096), just below the arena's start.
    fn arena()->VramArena {
        let mut a=VramArena::new();
        a.configure(4096,4096,4096,8192).unwrap();
        a.reserve_scanout_tail(4096,CURSOR_BYTES as u32,CURSOR_ALIGNMENT,CURSOR_LIMIT).unwrap();
        a
    }
    #[test]
    fn cursor_position_image_and_teardown_restore() {
        let mut bus=Mock{regs:[0;256],writes:vec![]};
        for i in 0x40..0x50 {bus.regs[i]=i as u8;}
        let original=bus.regs;
        let a=arena();
        let mut fb=vec![0xA5;8192];
        let mut c=CursorSession::acquire(&mut bus,&a,&mut fb,800,600,16,&[0x42;1024]).unwrap();
        assert_eq!(c.image_offset(),3072);
        assert!(!c.is_visible());
        c.position(&mut bus,-3,258);
        assert_eq!(bus.read(0x46),3);
        assert_eq!(bus.read(0x40),0);
        assert_eq!(bus.read(0x42),2);
        assert_eq!(bus.read(0x43),1);
        assert!(c.is_visible());
        c.position(&mut bus,i32::MIN,0);
        assert!(!c.is_visible());
        c.position(&mut bus,799,599);
        assert!(c.is_visible());
        // Show re-asserts the last position after a hide.
        c.hide(&mut bus);
        assert!(!c.is_visible());
        c.show(&mut bus);
        assert!(c.is_visible());
        assert_eq!(bus.read(0x40),799u16 as u8);
        assert_eq!(bus.read(0x42),599u16 as u8);
        c.set_colors(&mut bus,0x00112233,0x00445566);
        assert_eq!(bus.read(0x48),0x33);
        assert_eq!(bus.read(0x4E),0x44);
        assert!(c.set_image(&mut bus,&a,&mut fb,&[0;1023]).is_err());
        c.teardown(&mut bus);
        assert_eq!(bus.regs,original);
        // Teardown does NOT free the reserved region, and a client
        // allocation is unaffected either way: it starts at the
        // arena start (4096), because the cursor's block is pool
        // space below the arena — never the arena's to hand out,
        // held or not. The claim on it ends only with the arena.
        let mut a=a;
        let next=a.allocate(1024,1,1,1024).unwrap();
        assert_eq!(a.get(next).unwrap().offset,4096);
        assert!(fb[..3072].iter().all(|v|*v==0xA5));
        assert!(fb[3072..4096].iter().all(|v|*v==0x42));
        assert!(fb[4096..].iter().all(|v|*v==0xA5));
    }
    #[test]
    fn rejects_active_cursor_or_missing_mapping_without_register_writes() {
        let mut bus=Mock{regs:[0;256],writes:vec![]};
        let a=arena();
        let mut fb=vec![0;8192];
        bus.regs[0x50]=0xC1;
        assert!(CursorSession::acquire(&mut bus,&a,&mut fb,800,600,16,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
        bus.regs[0x50]=0;
        // A hidden previous cursor whose backing is the reserved
        // region itself (address registers hold 1024-byte units,
        // so 3 names offset 3072) is refused rather than overwritten.
        bus.regs[0x44]=3;
        assert!(CursorSession::acquire(&mut bus,&a,&mut fb,800,600,16,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
        bus.regs[0x44]=0;
        assert!(CursorSession::acquire(&mut bus,&a,&mut fb[..3072],800,600,16,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
        assert!(CursorSession::acquire(&mut bus,&a,&mut fb,800,600,8,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
    }
    #[test]
    fn acquire_without_a_reserved_region_is_not_configured() {
        let mut bus=Mock{regs:[0;256],writes:vec![]};
        // Configured for surfaces, but ConfigureArena's reservation
        // step never ran (or could not be placed under the limit).
        let mut a=VramArena::new();
        a.configure(4096,4096,4096,8192).unwrap();
        let mut fb=vec![0;8192];
        assert_eq!(
            CursorSession::acquire(&mut bus,&a,&mut fb,800,600,16,&[0;1024]).err(),
            Some(VBE_ERR_NOT_CONFIGURED)
        );
        assert!(bus.writes.is_empty());
    }

    #[test]
    fn legacy_regs_reselect_every_access_and_never_read_the_index() {
        let mut pio=SiliconPio::new();
        {
            let mut regs=LegacyCursorRegs(&mut pio);
            regs.write(0x40,0x12);
            regs.write(0x42,0x34);
            assert_eq!(regs.read(0x40),0x12);
            assert_eq!(regs.read(0x42),0x34);
            // The 4th colour slot stores nothing and leaves slot 1 alone.
            regs.write(0x48,0xA1);
            regs.write(0x4B,0xFF);
            assert_eq!(regs.read(0x4B),0x00);
            assert_eq!(regs.read(0x48),0xA1);
        }
        // The whole exchange ran without a single index-port read, and
        // every data-port access immediately follows its index select.
        assert_eq!(pio.index_reads.get(),0);
        for pair in pio.writes.windows(2) {
            if pair[1].0==CRTC_DATA_PORT {assert_eq!(pair[0].0,CRTC_INDEX_PORT);}
        }
        // The first access of all selects its register before touching data.
        assert_eq!(pio.writes[0],(CRTC_INDEX_PORT,0x40));
    }

    #[test]
    fn silicon_session_colours_restore_order_and_refusal() {
        let mut pio=SiliconPio::new();
        for i in 0x40..=0x50 {pio.regs[i as usize]=0xA0+(i-0x40) as u8;}
        pio.regs[0x50]=CURSOR_HIDDEN; // hidden: enable bit clear, acquire may proceed
        let mut before=[0u8;REG_COUNT];
        {
            let mut regs=LegacyCursorRegs(&mut pio);
            for (i,v) in before.iter_mut().enumerate() {*v=regs.read(FIRST_REG+i as u8);}
        }
        let a=arena();
        let mut fb=vec![0xA5;8192];
        {
            let mut regs=LegacyCursorRegs(&mut pio);
            let mut c=CursorSession::acquire(&mut regs,&a,&mut fb,800,600,16,&[0x42;1024]).unwrap();
            c.set_colors(&mut regs,0x00112233,0x00445566);
            assert_eq!(regs.read(0x48),0x33);
            assert_eq!(regs.read(0x49),0x22);
            assert_eq!(regs.read(0x4A),0x11);
            assert_eq!(regs.read(0x4C),0x66);
            assert_eq!(regs.read(0x4D),0x55);
            assert_eq!(regs.read(0x4E),0x44);
            // set_colors must not write the non-storing 4th slots at
            // all. (Checked before teardown: the restore legitimately
            // writes the saved values back to every register in the
            // range, 0x4B and 0x4F included.)
            assert!(regs.0.data_writes().iter().all(|&(idx,_)| idx!=0x4B && idx!=0x4F));
            c.teardown(&mut regs);
        }
        // Teardown restored the saved range byte-identical, control last:
        // the tail of the log is the hide write, then 0x40..=0x50 in order.
        let pairs=pio.data_writes();
        let tail=&pairs[pairs.len()-(REG_COUNT+1)..];
        assert_eq!(tail[0],(CURSOR_CONTROL,CURSOR_HIDDEN));
        for (i,&(idx,val)) in tail[1..].iter().enumerate() {
            assert_eq!(idx,FIRST_REG+i as u8);
            assert_eq!(val,before[i]);
        }
        {
            let mut regs=LegacyCursorRegs(&mut pio);
            for (i,&want) in before.iter().enumerate() {assert_eq!(regs.read(FIRST_REG+i as u8),want);}
        }
        assert_eq!(pio.index_reads.get(),0);
        // A visible firmware cursor is refused before any data write.
        let mut pio=SiliconPio::new();
        pio.regs[0x50]=CURSOR_SHOWN;
        let a=arena();
        let mut fb=vec![0;8192];
        let mut regs=LegacyCursorRegs(&mut pio);
        assert_eq!(CursorSession::acquire(&mut regs,&a,&mut fb,800,600,16,&[0;1024]).err(),Some(VBE_ERR_BUSY));
        assert!(pio.data_writes().is_empty());
        assert_eq!(pio.index_reads.get(),0);
    }
}
