//! Experimental Trident 64x64 two-color cursor engine.
//! Not enabled or advertised by VBE.JLM yet. Register semantics derived
//! from X.Org xf86-video-trident src/trident_dac.c (Trident*Cursor) and
//! qualified on DynaBook silicon (PLAN.md Phase 3): colours are three
//! stored bytes per colour, and CRTC access goes through the legacy
//! I/O ports because the BAR1 MMIO mirror cannot read CRTC state back
//! on the 8820. Requires independently qualified offscreen memory.
use crate::trident_2d::VgaPio;
use crate::vram_arena::{SurfaceHandle, VramArena};
use abi::vbe_abi::{VBE_ERR_BUSY, VBE_ERR_INVALID_RECT, VBE_ERR_UNSUPPORTED};

pub const CURSOR_BYTES: usize = 1024;
const CURSOR_CONTROL: u8 = 0x50;
const CURSOR_ENABLE: u8 = 0x80;
const CURSOR_HIDDEN: u8 = 0x41;
const CURSOR_SHOWN: u8 = 0xC1;
const FIRST_REG: u8 = 0x40;
const REG_COUNT: usize = 17;
// Conservative limit for initial qualification, even on later Trident chips.
const CURSOR_LIMIT: u32 = 4 * 1024 * 1024 - 4096;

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

/// Exclusive cursor session. The caller must sync the 2D engine and
/// establish ownership of a verified offscreen arena before acquisition.
/// No arbitrary framebuffer offset or raw physical address is accepted.
/// Release/drop restores all saved CRTC cursor registers before freeing VRAM.
pub struct CursorSession<'a, B: CursorRegs> {
    bus: &'a mut B,
    arena: &'a mut VramArena,
    mapped: &'a mut [u8],
    handle: SurfaceHandle,
    saved: [u8; REG_COUNT],
    width: u16,
    height: u16,
    visible: bool,
}
impl<'a, B: CursorRegs> CursorSession<'a, B> {
    /// image is the 1024-byte chipset-native two-color cursor image
    /// (64x64, MSB-first, swapped source/mask, interleaved every 32 bits).
    /// No interpretation of its bitplanes is guessed here.
    pub fn acquire(bus: &'a mut B, arena: &'a mut VramArena, mapped: &'a mut [u8],
                   width: u16, height: u16, bpp: u8, image: &[u8]) -> Result<Self,u32> {
        if !matches!(bpp,16|32) || width==0 || height==0 || width>4096 || height>4096 {
            return Err(VBE_ERR_UNSUPPORTED);
        }
        if image.len()!=CURSOR_BYTES { return Err(VBE_ERR_INVALID_RECT); }
        let mut saved=[0u8;REG_COUNT];
        for (i,v) in saved.iter_mut().enumerate() { *v=bus.read(FIRST_REG+i as u8); }
        // Never take over a firmware/previous application's visible cursor.
        if saved[REG_COUNT-1]&CURSOR_ENABLE!=0 { return Err(VBE_ERR_BUSY); }
        let handle=arena.allocate(1024,1,1,1024)?;
        let s=arena.get(handle)?;
        if s.offset >= CURSOR_LIMIT || s.offset+s.length > CURSOR_LIMIT {
            arena.free(handle)?;
            return Err(VBE_ERR_UNSUPPORTED);
        }
        // A hidden previous cursor can still have an image worth preserving.
        // Never overwrite the saved cursor's backing region.
        let previous=(u32::from(saved[4]) | (u32::from(saved[5])<<8))*1024;
        if s.offset < previous+1024 && previous < s.offset+s.length {
            arena.free(handle)?;
            return Err(VBE_ERR_BUSY);
        }
        if let Err(code)=arena.upload(handle,mapped,image) {
            arena.free(handle)?;
            return Err(code);
        }
        bus.write(CURSOR_CONTROL,CURSOR_HIDDEN);
        let addr=s.offset/1024;
        bus.write(0x44,addr as u8);
        bus.write(0x45,(addr>>8) as u8);
        Ok(Self { bus, arena, mapped, handle, saved, width, height, visible:false })
    }
    pub fn set_image(&mut self,image:&[u8])->Result<(),u32> {
        if image.len()!=CURSOR_BYTES { return Err(VBE_ERR_INVALID_RECT); }
        self.bus.write(CURSOR_CONTROL,CURSOR_HIDDEN);
        self.visible=false;
        self.arena.upload(self.handle,self.mapped,image)
    }
    pub fn set_colors(&mut self,fg:u32,bg:u32) {
        // Colours are 24-bit: silicon showed the 4th byte of each group
        // (0x4B / 0x4F) stores nothing and does not alias the other
        // slots, so writing it would only pretend a stored byte exists.
        // X.Org writes four bytes because its colour values are 32-bit;
        // its top byte is always zero and lands nowhere. Only the three
        // stored bytes are written here.
        for (i,v) in fg.to_le_bytes().iter().take(3).enumerate(){self.bus.write(0x48+i as u8,*v);}
        for (i,v) in bg.to_le_bytes().iter().take(3).enumerate(){self.bus.write(0x4C+i as u8,*v);}
    }
    /// x/y are top-left coordinates after client-side hotspot adjustment.
    /// Completely offscreen positions hide the cursor. Partial negative
    /// coordinates use offsets rather than wrapping to positive positions.
    pub fn position(&mut self,x:i32,y:i32) {
        if x<=-64 || y<=-64 || x>=i32::from(self.width) || y>=i32::from(self.height) {
            self.hide(); return;
        }
        let px=x.max(0) as u16;
        let py=y.max(0) as u16;
        self.bus.write(0x46,(-x.min(0)) as u8);
        self.bus.write(0x47,(-y.min(0)) as u8);
        self.bus.write(0x40,px as u8);
        self.bus.write(0x41,(px>>8) as u8 & 0x0F);
        self.bus.write(0x42,py as u8);
        self.bus.write(0x43,(py>>8) as u8 & 0x0F);
        self.bus.write(CURSOR_CONTROL,CURSOR_SHOWN);
        self.visible=true;
    }
    pub fn hide(&mut self) {
        self.bus.write(CURSOR_CONTROL,CURSOR_HIDDEN);
        self.visible=false;
    }
    pub fn is_visible(&self)->bool {self.visible}
}
impl<B:CursorRegs> Drop for CursorSession<'_, B> {
    fn drop(&mut self) {
        self.hide();
        for (i,v) in self.saved.iter().enumerate() { self.bus.write(FIRST_REG+i as u8,*v); }
        let _=self.arena.free(self.handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mock { regs:[u8;256], writes:Vec<(u8,u8)> }
    impl CursorRegs for Mock {
        fn read(&mut self,index:u8)->u8 {self.regs[index as usize]}
        fn write(&mut self,index:u8,value:u8){self.regs[index as usize]=value; self.writes.push((index,value));}
    }
    fn arena()->VramArena {let mut a=VramArena::new();a.configure(4096,4096,4096,8192).unwrap();a}
    #[test]
    fn cursor_position_image_and_drop_restore() {
        let mut bus=Mock{regs:[0;256],writes:vec![]};
        for i in 0x40..0x50 {bus.regs[i]=i as u8;}
        let original=bus.regs;
        let mut a=arena();
        let mut fb=vec![0xA5;8192];
        {
            let mut c=CursorSession::acquire(&mut bus,&mut a,&mut fb,800,600,16,&[0x42;1024]).unwrap();
            assert!(!c.is_visible());
            c.position(-3,258);
            assert_eq!(c.bus.read(0x46),3);
            assert_eq!(c.bus.read(0x40),0);
            assert_eq!(c.bus.read(0x42),2);
            assert_eq!(c.bus.read(0x43),1);
            assert!(c.is_visible());
            c.position(i32::MIN,0);
            assert!(!c.is_visible());
            c.position(799,599);
            assert!(c.is_visible());
            c.set_colors(0x00112233,0x00445566);
            assert_eq!(c.bus.read(0x48),0x33);
            assert_eq!(c.bus.read(0x4E),0x44);
            assert!(c.set_image(&[0;1023]).is_err());
        }
        assert_eq!(bus.regs,original);
        let next=a.allocate(1024,1,1,1024).unwrap();
        assert_eq!(a.get(next).unwrap().offset,4096);
        assert!(fb[..4096].iter().all(|v|*v==0xA5));
        assert!(fb[4096..5120].iter().all(|v|*v==0x42));
        assert!(fb[5120..].iter().all(|v|*v==0xA5));
    }
    #[test]
    fn rejects_active_cursor_or_missing_mapping_without_register_writes() {
        let mut bus=Mock{regs:[0;256],writes:vec![]};
        let mut a=arena();
        let mut fb=vec![0;8192];
        bus.regs[0x50]=0xC1;
        assert!(CursorSession::acquire(&mut bus,&mut a,&mut fb,800,600,16,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
        bus.regs[0x50]=0;
        bus.regs[0x44]=4;
        assert!(CursorSession::acquire(&mut bus,&mut a,&mut fb,800,600,16,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
        bus.regs[0x44]=0;
        assert!(CursorSession::acquire(&mut bus,&mut a,&mut fb[..4096],800,600,16,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
        assert!(CursorSession::acquire(&mut bus,&mut a,&mut fb,800,600,8,&[0;1024]).is_err());
        assert!(bus.writes.is_empty());
    }

    /// Port-level model of the register file silicon actually showed
    /// (VBECURP, PLAN.md Phase 3): legacy indexed access is consistent,
    /// and the 4th colour slot (0x4B / 0x4F) stores nothing, reads 00,
    /// and does not alias the other slots. Index-port reads are counted
    /// so tests can prove the session never depends on them.
    struct SiliconPio {
        index: u8,
        regs: [u8;256],
        writes: Vec<(u16,u8)>,
        index_reads: core::cell::Cell<u32>,
    }
    impl SiliconPio {
        fn new()->Self {Self{index:0,regs:[0;256],writes:vec![],index_reads:core::cell::Cell::new(0)}}
        /// Fold the raw port-write log into (register, value) data writes.
        fn data_writes(&self)->Vec<(u8,u8)> {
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
        let mut a=arena();
        let mut fb=vec![0xA5;8192];
        {
            let mut regs=LegacyCursorRegs(&mut pio);
            let mut c=CursorSession::acquire(&mut regs,&mut a,&mut fb,800,600,16,&[0x42;1024]).unwrap();
            c.set_colors(0x00112233,0x00445566);
            assert_eq!(c.bus.read(0x48),0x33);
            assert_eq!(c.bus.read(0x49),0x22);
            assert_eq!(c.bus.read(0x4A),0x11);
            assert_eq!(c.bus.read(0x4C),0x66);
            assert_eq!(c.bus.read(0x4D),0x55);
            assert_eq!(c.bus.read(0x4E),0x44);
            // set_colors must not write the non-storing 4th slots at all.
            assert!(c.bus.0.data_writes().iter().all(|&(idx,_)| idx!=0x4B && idx!=0x4F));
        }
        // Drop restored the saved range byte-identical, control last:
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
        let mut a=arena();
        let mut fb=vec![0;8192];
        let mut regs=LegacyCursorRegs(&mut pio);
        assert_eq!(CursorSession::acquire(&mut regs,&mut a,&mut fb,800,600,16,&[0;1024]).err(),Some(VBE_ERR_BUSY));
        assert!(pio.data_writes().is_empty());
        assert_eq!(pio.index_reads.get(),0);
    }
}
