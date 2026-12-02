//! Reversible bridge configuration for a claimed, initially inactive socket.
//! No allocation, power control or child DMA is performed by this layer.
use crate::{SlotResources, TOPIC95_VID, TOPIC95_DID, topic95_bridge_control};

pub trait ConfigIo {
    fn read(&mut self, offset: u8) -> u32;
    fn write(&mut self, offset: u8, value: u32);
}
const OFFSETS: [u8; 16] = [4, 0x10, 0x18, 0x1c, 0x20, 0x24, 0x28, 0x2c, 0x30, 0x3c, 0x34, 0x38, 0x44, 0x90, 0xa0, 0x0c];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error { Absent, Active, Invalid, Readback }
pub struct Snapshot { values: [u32; 16] }
impl Snapshot {
    pub fn capture(io: &mut impl ConfigIo) -> Result<Self, Error> {
        Self::capture_inner(io,None)
    }
    /// Only for a separately authorized DynaBook boot profile. The BIOS
    /// leaves decode/master bits set despite unassigned BARs and windows.
    pub fn capture_dynabook(io: &mut impl ConfigIo, slot:u8) -> Result<Self, Error> {
        if slot>1{return Err(Error::Invalid);}
        Self::capture_inner(io,Some(slot))
    }
    fn capture_inner(io: &mut impl ConfigIo, slot:Option<u8>) -> Result<Self, Error> {
        if io.read(0) != (u32::from(TOPIC95_DID) << 16 | u32::from(TOPIC95_VID)) {
            return Err(Error::Absent);
        }
        let mut values = [0; 16];
        for (i, off) in OFFSETS.iter().enumerate() {
            values[i] = io.read(*off);
            if values[i] == u32::MAX { return Err(Error::Absent); }
        }
        // Refuse existing live decoding/mastering; do not seize a configured bridge.
        if values[0] & 7 != 0 {
            let expected=match slot{Some(0)=>0x00030300,Some(1)=>0x00040400,_=>return Err(Error::Active)};
            if values[0]&0xffff!=7 || values[1]!=0 || values[2]&0x00ff_ffff!=expected ||
                [3,4,5,6,7,8,10,11].iter().any(|&i|values[i]!=0) ||
                io.read(8)!=0x06070032 || values[9]&0xff!=0xff {return Err(Error::Active);}
        }
        Ok(Self { values })
    }
    /// Stage an inactive bridge with reset asserted and decoding disabled.
    /// Caller must validate resources against firmware and acquire the lease.
    pub fn stage(&self, io: &mut impl ConfigIo, r: SlotResources, rev: u8) -> Result<(), Error> {
        crate::resources::validate(r, &[], &[]).map_err(|_| Error::Invalid)?;
        let cmd=io.read(4);
        if cmd==u32::MAX || cmd&0xffff!=self.values[0]&0xffff {return Err(Error::Active);}
        io.write(4,cmd&0xfff8);
        if io.read(4)&7!=0{return Err(Error::Readback);}
        let ctrl = topic95_bridge_control((self.values[9] >> 16) as u16, rev, true);
        io.write(0x3c, (u32::from(ctrl) << 16) | (self.values[9] & 0xff00) | u32::from(r.irq_line));
        io.write(0x10, r.bar0_phys);
        // C4.6: match the proven integrated bridge timing while decode is
        // disabled and reset asserted. Preserve header/BIST upper bytes.
        io.write(0x0c, (self.values[15] & 0xffff0000) | 0xa808);
        io.write(0x18, 0xb0000000 | u32::from(r.sec_bus) * 0x10100);
        io.write(0x1c, r.mem0_base);
        io.write(0x20, r.mem0_limit);
        io.write(0x24, 0xffff_f000);
        io.write(0x28, 0);
        io.write(0x2c, 0xfffc);
        io.write(0x30, 0);
        io.write(0x34, 0xfffc);
        io.write(0x38, 0);
        io.write(0x44, 0);
        io.write(0x90, self.values[13] | 1);
        let pin = if self.values[14] & 0x2000 != 0 { 0x2000 } else { 0x1000 };
        io.write(0xa0, (self.values[14] & !0x3000) | pin | 0x800001c0);
        // Disable optional posted-write forwarding for the experimental DMA path.
        let bridge=io.read(0x3c);
        if bridge==u32::MAX{return Err(Error::Readback);}
        io.write(0x3c,bridge&!(u32::from(crate::CB_BRIDGE_POSTEN)<<16));
        if io.read(0x3c)&(u32::from(crate::CB_BRIDGE_POSTEN)<<16)!=0{return Err(Error::Readback);}
        // C4.7a physical run 46315399143: the exact rev32 slot-zero
        // firmware profile latched primary latency A8, but not cache-line
        // 08 or secondary latency B0. Accept only the observed pair, not
        // arbitrary masks, and only for the original captured boot state.
        let timing=io.read(0x0c);
        let buses=io.read(0x18);
        let bus_numbers=u32::from(r.sec_bus)*0x10100;
        let requested=(timing==((self.values[15]&0xffff0000)|0xa808))
            && buses==(0xb0000000|bus_numbers);
        let observed=rev==0x32 && r.sec_bus==2
            && r.bar0_phys==0xf7e00000 && r.mem0_base==0xf7d00000
            && r.mem0_limit==0xf7dff000 && r.irq_line==11
            && self.values[15]==0x00824000 && self.values[2]==0x00030300
            && self.values[0]&0xffff==7
            && timing==0x0082a800 && buses==0x00020200;
        if io.read(0x10) & !0xfff != r.bar0_phys ||
            !(requested || observed) ||
            io.read(0x1c) & !0xfff != r.mem0_base ||
            io.read(0x20) & !0xfff != r.mem0_limit {
            return Err(Error::Readback);
        }
        Ok(())
    }
    /// Only after child DMA is stopped and socket power is off. Keep decoding
    /// disabled throughout restoration; never echo PCI status W1C bits.
    pub fn restore(&self, io: &mut impl ConfigIo) -> Result<(), Error> {
        if io.read(0) != (u32::from(TOPIC95_DID) << 16 | u32::from(TOPIC95_VID)) {
            return Err(Error::Absent);
        }
        io.write(4, self.values[0] & 0xfff8);
        if io.read(4) & 7 != 0 { return Err(Error::Readback); }
        for i in 1..OFFSETS.len() { io.write(OFFSETS[i], self.values[i]); }
        for i in 1..OFFSETS.len() {
            if io.read(OFFSETS[i]) != self.values[i] { return Err(Error::Readback); }
        }
        io.write(4, self.values[0] & 0xffff);
        if io.read(4) & 0xffff != self.values[0] & 0xffff { return Err(Error::Readback); }
        Ok(())
    }
}
/// C4.10c: reassert the same already claimed MEM0 window after socket power-up.
/// C4.12: the asserted command is 6, not 2. The ToPIC97 register specification
/// defines bridge Command bit 2 (Bus Master) as "enable to act as a master on
/// the PCI Bus and CardBus": with it clear, the bridge cannot drive a forwarded
/// host memory read onto the CardBus at all, which is why child MMIO reads
/// returned all-ones under command 2 while config cycles and the bridge's own
/// socket BAR answered. This bit is not the DMA gate — that is the child's
/// Bus Master bit plus descriptor programming, and the child stays
/// memory-only here. Entry accepts 2 (fresh from open_socket) or 6 (Stage 5
/// re-entry) so the reassert stays idempotent. The original Snapshot owns
/// rollback.
pub fn reassert_memory_window(io:&mut impl ConfigIo,r:SlotResources)->Result<(),Error>{
    if crate::slot_resources(0)!=Some(r)||io.read(0)!=0x06171179
        ||io.read(8)!=0x06070032||(io.read(4)&0xffff!=2 && io.read(4)&0xffff!=6)
        ||io.read(0x10)!=r.bar0_phys||io.read(0x18)&0xffffff!=0x020200
        ||io.read(0x3c)==u32::MAX||io.read(0x3c)&(u32::from(crate::CB_BRIDGE_CRST)<<16)!=0
        ||io.read(0x1c)!=r.mem0_base||io.read(0x20)!=r.mem0_limit
    {return Err(Error::Invalid);}
    io.write(0x1c,r.mem0_base);
    io.write(0x20,r.mem0_limit);
    io.write(4,6);
    if io.read(0x1c)!=r.mem0_base||io.read(0x20)!=r.mem0_limit||io.read(4)&0xffff!=6{return Err(Error::Readback);}
    Ok(())
}
/// C4.10b: only the known unassigned sibling function, never a live slot.
/// Snapshot/claim survives failed readback until command restoration is verified.
pub struct SiblingIsolation { held:bool, original:Option<u16> }
impl SiblingIsolation {
    const CLAIM:crate::lifecycle::Claim=crate::lifecycle::Claim{kind:1,a:(17<<3)|1,b:0};
    pub const fn new()->Self{Self{held:false,original:None}}
    pub fn begin(&mut self,io:&mut (impl ConfigIo+crate::lifecycle::Broker))->bool{
        if self.held || io.read(0)!=0x06171179 || io.read(8)!=0x06070032
            || io.read(4)!=0x04900007 || io.read(0x0c)!=0x00824000
            || io.read(0x18)!=0x00040400 || io.read(0x3c)!=0x000002ff
            || [0x10,0x1c,0x20,0x24,0x28,0x2c,0x30,0x34,0x38].iter().any(|&o|io.read(o)!=0)
        {return false;}
        if !io.claim(Self::CLAIM){return false;}
        self.held=true;self.original=Some(7);
        // No W1C status echo, no new decode, no new mastering.
        io.write(4,0);
        io.read(4)==0x04900000
    }
    pub fn end(&mut self,io:&mut (impl ConfigIo+crate::lifecycle::Broker))->bool{
        if !self.held{return true;}
        if let Some(old)=self.original{
            if io.read(0)!=0x06171179||io.read(0x10)!=0||io.read(0x18)!=0x00040400
                || [0x1c,0x20,0x24,0x28,0x2c,0x30,0x34,0x38].iter().any(|&o|io.read(o)!=0)
            {return false;}
            io.write(4,u32::from(old));
            if io.read(4)!=0x04900007{return false;}
            self.original=None;
        }
        if !io.release(Self::CLAIM){return false;}
        self.held=false;true
    }
}
impl Default for SiblingIsolation{fn default()->Self{Self::new()}}
#[cfg(test)]
mod tests {
    use super::*;
    struct Mock { regs: [u32;64], ignore: Option<u8>, bad_status_write: bool, masked_timing: bool }
    impl ConfigIo for Mock {
        fn read(&mut self, o:u8)->u32 { self.regs[o as usize/4] }
        fn write(&mut self,o:u8,v:u32) {
            let v=if self.masked_timing {match o {0x0c=>v&!0xff,0x18=>v&0x00ffffff,_=>v}}else{v};
            if o==4 && v>>16!=0 { self.bad_status_write=true; }
            if self.ignore!=Some(o) { self.regs[o as usize/4]=v; }
        }
    }
    fn fixture()->Mock {
        let mut m=Mock{regs:[0;64],ignore:None,bad_status_write:false,masked_timing:false};
        m.regs[0]=0x06171179; m.regs[1]=0xabcd0000; m
    }
    struct SiblingMock{regs:[u32;64],held:bool,ignore:bool,release_fail:bool}
    impl ConfigIo for SiblingMock{
        fn read(&mut self,o:u8)->u32{self.regs[o as usize/4]}
        fn write(&mut self,o:u8,v:u32){assert_eq!(o,4);assert_eq!(v>>16,0);assert!(self.held);if !self.ignore{self.regs[1]=(self.regs[1]&0xffff0000)|v;}}
    }
    impl crate::lifecycle::Broker for SiblingMock{
        fn claim(&mut self,c:crate::lifecycle::Claim)->bool{assert_eq!(c,SiblingIsolation::CLAIM);if self.held{return false;}self.held=true;true}
        fn release(&mut self,c:crate::lifecycle::Claim)->bool{assert_eq!(c,SiblingIsolation::CLAIM);if self.release_fail{return false;}assert_eq!(self.regs[1],0x04900007);self.held=false;true}
    }
    fn sibling()->SiblingMock{let mut m=SiblingMock{regs:[0;64],held:false,ignore:false,release_fail:false};m.regs[0]=0x06171179;m.regs[1]=0x04900007;m.regs[2]=0x06070032;m.regs[3]=0x00824000;m.regs[6]=0x00040400;m.regs[15]=0x2ff;m}
    #[test]fn sibling_command_only_and_restore(){
        let mut m=sibling();let before=m.regs;let mut s=SiblingIsolation::new();
        assert!(s.begin(&mut m));assert_eq!(m.regs[1],0x04900000);
        assert_eq!(&m.regs[2..],&before[2..]);assert!(m.held);
        assert!(s.end(&mut m));assert_eq!(m.regs,before);assert!(!m.held);
    }
    #[test]fn sibling_refuses_configured_or_unclaimed(){
        let mut m=sibling();m.regs[4]=0xf7e01000;let before=m.regs;let mut s=SiblingIsolation::new();
        assert!(!s.begin(&mut m));assert_eq!(m.regs,before);assert!(!m.held);
        m.regs[4]=0;m.held=true;assert!(!s.begin(&mut m));assert_eq!(m.regs[1],0x04900007);
    }
    #[test]fn sibling_readback_failure_retains_until_restore(){
        let mut m=sibling();let mut s=SiblingIsolation::new();
        m.ignore=true;assert!(!s.begin(&mut m));assert!(m.held);
        m.ignore=false;assert!(s.end(&mut m));assert!(!m.held);
        assert!(s.begin(&mut m));m.ignore=true;assert!(!s.end(&mut m));assert!(m.held);
        m.ignore=false;m.release_fail=true;assert!(!s.end(&mut m));assert!(m.held);
        m.release_fail=false;assert!(s.end(&mut m));assert!(!m.held);
    }
    #[test]
    fn post_power_reassert_enables_cardbus_forwarding_and_is_restorable(){
        let mut m=masked_fixture();let r=crate::slot_resources(0).unwrap();
        let s=Snapshot::capture_dynabook(&mut m,0).unwrap();
        s.stage(&mut m,r,0x32).unwrap();m.regs[1]=0x04900002;m.regs[15]&=!(u32::from(crate::CB_BRIDGE_CRST)<<16);
        let before=m.regs;
        reassert_memory_window(&mut m,r).unwrap();
        assert_eq!(m.regs[1]&0xffff,6);assert_eq!(&m.regs[2..],&before[2..]);
        assert!(!m.bad_status_write);
        // Idempotent at the asserted state (Stage 5 re-entry).
        reassert_memory_window(&mut m,r).unwrap();
        assert_eq!(m.regs[1]&0xffff,6);
        // I/O decode is never part of the asserted state.
        m.regs[1]=7;let bad=m.regs;
        assert_eq!(reassert_memory_window(&mut m,r),Err(Error::Invalid));assert_eq!(m.regs,bad);
        m.regs[1]=2;m.regs[7]=0;
        assert_eq!(reassert_memory_window(&mut m,r),Err(Error::Invalid));
        m.regs[7]=r.mem0_base;m.regs[15]|=u32::from(crate::CB_BRIDGE_CRST)<<16;
        assert_eq!(reassert_memory_window(&mut m,r),Err(Error::Invalid));
        s.restore(&mut m).unwrap();assert_eq!(m.regs[1]&0xffff,7);assert_eq!(m.regs[4],0);
    }
    #[test]
    fn stage_and_restore() {
        let mut m=fixture(); let s=Snapshot::capture(&mut m).unwrap();
        let r=crate::slot_resources(0).unwrap();
        s.stage(&mut m,r,0x32).unwrap();
        assert_eq!(m.read(4)&7,0);
        assert_eq!(m.read(0x10),r.bar0_phys);
        s.restore(&mut m).unwrap();
        assert_eq!(m.read(0x10),0);
        assert!(!m.bad_status_write);
    }
    #[test]
    fn exact_dynabook_unassigned_boot_profile() {
        let mut m=fixture();m.regs[1]=0x04900007;m.regs[2]=0x06070032;
        m.regs[6]=0x00030300;m.regs[15]=0x000001ff;
        assert!(matches!(Snapshot::capture(&mut m),Err(Error::Active)));
        let s=Snapshot::capture_dynabook(&mut m,0).unwrap();
        s.stage(&mut m,crate::slot_resources(0).unwrap(),0x32).unwrap();
        assert_eq!(m.read(4)&7,0);
        s.restore(&mut m).unwrap();
        assert_eq!(m.read(4)&7,7);
        m.regs[4]=0xf7e00000;
        assert!(matches!(Snapshot::capture_dynabook(&mut m,0),Err(Error::Active)));
    }
    #[test]
    fn integrated_timing_is_staged_and_restored() {
        let mut m=fixture();
        m.regs[3]=0x00824000; m.regs[6]=0x00030300;
        let s=Snapshot::capture(&mut m).unwrap();
        let r=crate::slot_resources(0).unwrap();
        s.stage(&mut m,r,0x32).unwrap();
        assert_eq!(m.read(0x0c),0x0082a808);
        assert_eq!(m.read(0x18),0xb0020200);
        assert_eq!(m.read(4)&7,0);
        s.restore(&mut m).unwrap();
        assert_eq!(m.read(0x0c),0x00824000);
        assert_eq!(m.read(0x18),0x00030300);
    }
    #[test]
    fn timing_readback_failure_refused() {
        for offset in [0x0c,0x18] {
            let mut m=fixture(); let s=Snapshot::capture(&mut m).unwrap();
            m.ignore=Some(offset);
            assert_eq!(s.stage(&mut m,crate::slot_resources(0).unwrap(),0x32),Err(Error::Readback));
            assert_eq!(m.read(4)&7,0);
            m.ignore=None; s.restore(&mut m).unwrap();
        }
    }
    fn masked_fixture()->Mock {
        let mut m=fixture();
        m.regs[1]=0x04900007; m.regs[2]=0x06070032;
        m.regs[3]=0x00824000; m.regs[6]=0x00030300; m.regs[15]=0x1ff;
        m.masked_timing=true;
        m
    }
    #[test]
    fn observed_rev32_timing_pair_stages_and_restores() {
        let mut m=masked_fixture(); let before=m.regs;
        let s=Snapshot::capture_dynabook(&mut m,0).unwrap();
        s.stage(&mut m,crate::slot_resources(0).unwrap(),0x32).unwrap();
        assert_eq!(m.read(0x0c),0x0082a800);
        assert_eq!(m.read(0x18),0x00020200);
        assert_eq!(m.read(4)&7,0);
        s.restore(&mut m).unwrap();
        // Mock models PCI command writes without emulating read-only status.
        assert_eq!(m.read(4)&0xffff,before[1]&0xffff);
        assert_eq!(m.read(0x0c),before[3]);
        assert_eq!(m.read(0x18),before[6]);
    }
    #[test]
    fn observed_timing_is_not_generalized() {
        for case in 0..4 {
            let mut m=masked_fixture();
            if case==1 {m.regs[3]=0x00822000;}
            let s=Snapshot::capture_dynabook(&mut m,0).unwrap();
            let rev=if case==0{0x31}else{0x32};
            if case==2 {m.ignore=Some(0x0c);}
            if case==3 {m.ignore=Some(0x18);}
            assert_eq!(s.stage(&mut m,crate::slot_resources(0).unwrap(),rev),Err(Error::Readback));
            assert_eq!(m.read(4)&7,0);
        }
    }
    #[test]
    fn refuses_active_and_detects_failed_write() {
        let mut m=fixture(); m.regs[1]|=4;
        assert!(matches!(Snapshot::capture(&mut m),Err(Error::Active)));
        m.regs[1]&=!4; let s=Snapshot::capture(&mut m).unwrap();
        m.ignore=Some(0x10);
        assert_eq!(s.stage(&mut m,crate::slot_resources(0).unwrap(),0x32),Err(Error::Readback));
        m.ignore=None; s.restore(&mut m).unwrap();
    }
}
