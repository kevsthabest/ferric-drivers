//! AR2413 child enumeration and DMA enable contract. Caller owns bridge
//! and child PCI function, and has audited the containing aperture.
use crate::{config::ConfigIo, SlotResources};
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Error{Absent,Unsupported,Active,Range,Readback}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Child {pub vendor:u16,pub device:u16,pub revision:u8,pub subsystem:u32,pub bar:u32,pub irq:u8}
pub const AR2413_MMIO_BYTES:u32=65536;
/// Walk the PCI capability list (up to 16 entries) to find PM cap 0x01.
fn find_pm_cap(io:&mut impl ConfigIo)->Option<u8>{
    if io.read(4)&0x00100000==0{return None;}
    let mut ptr=(io.read(0x34)&0xfc) as u8;
    for _ in 0..16 {
        if ptr<0x40 || ptr==0xfc { return None; }
        let cap=io.read(ptr);
        if cap==u32::MAX { return None; }
        if cap&0xff==1 { return Some(ptr); }
        let next=((cap>>8)&0xfc) as u8;
        if next==0 || next==ptr { return None; }
        ptr=next;
    }
    None
}
fn power_d0(io:&mut impl ConfigIo)->bool{
    let Some(pm)=find_pm_cap(io) else { return false; };
    let csr=io.read(pm+4);
    csr!=u32::MAX && csr&3==0
}
fn ensure_power_d0(io:&mut impl ConfigIo)->bool{
    let Some(pm)=find_pm_cap(io) else { return false; };
    let csr=io.read(pm+4);
    if csr==u32::MAX { return false; }
    if csr&3!=0 {
        io.write(pm+4, csr&!3);
        let after=io.read(pm+4);
        if after==u32::MAX || after&3!=0 { return false; }
    }
    true
}
pub fn enumerate(io:&mut impl ConfigIo,r:SlotResources)->Result<Child,Error>{
    let id=io.read(0);
    if id==u32::MAX||id as u16==0{return Err(Error::Absent);}
    if id!=0x001a168c || io.read(8)>>8!=0x020000 || (io.read(12)>>16)&0xff!=0{return Err(Error::Unsupported);}
    let cmd=io.read(4);
    if cmd==u32::MAX||cmd&7!=0{return Err(Error::Active);}
    let bar=io.read(0x10);
    if bar==u32::MAX||bar&7!=0||bar&!0xf!=0{return Err(Error::Active);}
    let end=u64::from(r.mem0_base)+u64::from(AR2413_MMIO_BYTES);
    if r.mem0_base==0||r.mem0_base&(AR2413_MMIO_BYTES-1)!=0||end>u64::from(r.mem0_limit)+4096{return Err(Error::Range);}
    Ok(Child{vendor:id as u16,device:(id>>16) as u16,revision:io.read(8) as u8,subsystem:io.read(0x2c),bar:r.mem0_base,irq:r.irq_line})
}
// The known working AR2413 configuration uses 32-byte cache lines and latency A8.
const PCI_TIMING:u32=0xa808;
pub struct ChildConfig{command:u16,bar:u32,irq:u32,timing:u32}
impl ChildConfig{
    /// Configure memory decoding only. No DMA permission is granted here.
    pub fn prepare(io:&mut impl ConfigIo,c:Child)->Result<Self,Error>{
        if io.read(0)!=0x001a168c{return Err(Error::Absent);}
        let cmd=io.read(4);
        if cmd==u32::MAX||cmd&7!=0{return Err(Error::Active);}
        let bar=io.read(0x10);let irq=io.read(0x3c);
        if bar!=0||irq==u32::MAX{return Err(Error::Active);}
        if !ensure_power_d0(io){return Err(Error::Unsupported);}
        let timing=io.read(0x0c);
        let rto=io.read(0x40);
        if timing==u32::MAX||rto==u32::MAX{return Err(Error::Absent);}
        let old=Self{command:cmd as u16,bar,irq,timing};
        // Clear PCI RETRY_TIMEOUT (config byte 0x41) per Linux ath5k/pci.c.
        if rto&0xff00!=0 { io.write(0x40, rto&!0xff00); }
        io.write(0x0c,(timing&0xffff0000)|PCI_TIMING);
        io.write(0x10,c.bar);
        io.write(0x3c,(irq&0xffffff00)|u32::from(c.irq));
        io.write(4,u32::from(old.command)|2);
        // Preserve snapshot even on readback failure: caller must retain
        // ownership and use restore before releasing its child claim.
        Ok(old)
    }
    pub fn verify(io:&mut impl ConfigIo,c:Child)->Result<(),Error>{
        if io.read(0)!=0x001a168c || !power_d0(io) || io.read(0x10)&!0xf!=c.bar || io.read(4)&7!=2 || io.read(0x0c)&0xffff!=PCI_TIMING || io.read(0x3c)&0xff!=u32::from(c.irq){return Err(Error::Readback);}
        Ok(())
    }
    /// Caller must have masked interrupts, stopped engines and verified idle.
    pub fn restore(&self,io:&mut impl ConfigIo)->Result<(),Error>{
        if io.read(0)!=0x001a168c{return Err(Error::Absent);}
        io.write(4,u32::from(self.command)&!7);
        if io.read(4)&7!=0{return Err(Error::Readback);}
        io.write(0x0c,self.timing);
        io.write(0x10,self.bar);
        io.write(0x3c,self.irq);
        if io.read(0x0c)!=self.timing||io.read(0x10)!=self.bar||io.read(0x3c)!=self.irq{return Err(Error::Readback);}
        io.write(4,u32::from(self.command));
        if io.read(4)&0xffff!=u32::from(self.command){return Err(Error::Readback);}
        Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    struct Mock{regs:[u32;64]}
    impl ConfigIo for Mock{
        fn read(&mut self,o:u8)->u32{self.regs[o as usize/4]}
        fn write(&mut self,o:u8,v:u32){if o==4{assert_eq!(v>>16,0);}self.regs[o as usize/4]=if o==4{(self.regs[1]&0xffff0000)|(v&0xffff)}else{v};}
    }
    fn fixture()->Mock{let mut m=Mock{regs:[0;64]};m.regs[0]=0x001a168c;m.regs[1]=0x00100000;m.regs[13]=0x44;m.regs[17]=1;m.regs[2]=0x02000001;m.regs[11]=0x3b081186;m}
    #[test]fn enumeration_and_memory_only(){
        let mut m=fixture();let c=enumerate(&mut m,crate::slot_resources(0).unwrap()).unwrap();
        assert_eq!(c.bar,0xf7d00000);assert_eq!(c.subsystem,0x3b081186);
        let s=ChildConfig::prepare(&mut m,c).unwrap();ChildConfig::verify(&mut m,c).unwrap();
        assert_eq!(m.read(4)&7,2);assert_eq!(m.read(0x0c)&0xffff,PCI_TIMING);
        s.restore(&mut m).unwrap();assert_eq!(m.read(4)&7,0);assert_eq!(m.read(0x0c),0);
    }
    #[test]fn wakes_non_d0_and_clears_retry_timeout(){
        let mut m=fixture();let c=enumerate(&mut m,crate::slot_resources(0).unwrap()).unwrap();
        m.regs[18]=3;m.regs[16]=0x0000_8000;
        let s=ChildConfig::prepare(&mut m,c).unwrap();
        ChildConfig::verify(&mut m,c).unwrap();
        assert_eq!(m.read(0x48)&3,0);
        assert_eq!(m.read(0x40)&0xff00,0);
        s.restore(&mut m).unwrap();
    }
    #[test]fn reject_wrong_card_and_active_dma(){
        let mut m=fixture();let r=crate::slot_resources(0).unwrap();m.regs[1]|=4;
        assert_eq!(enumerate(&mut m,r),Err(Error::Active));m.regs[1]&=!4;m.regs[0]=0x12345678;
        assert_eq!(enumerate(&mut m,r),Err(Error::Unsupported));
    }
}

use crate::lifecycle::{Broker,Claim};

/// The bridge owns the child BDF while configured. The consumer borrows it
/// through the session, rather than making a conflicting FRES claim.
pub struct ChildLease {
    claim:Claim,
    held:bool,
    snapshot:Option<ChildConfig>,
    child:Option<Child>,
}
impl ChildLease {
    pub fn new(bus:u8)->Self{
        Self{claim:Claim{kind:1,a:u32::from(bus)<<8,b:0},held:false,snapshot:None,child:None}
    }
    pub fn setup(&mut self,io:&mut (impl ConfigIo+Broker),r:SlotResources)->Result<Child,Error>{
        if self.held || self.claim.a!=u32::from(r.sec_bus)<<8{return Err(Error::Active);}
        let c=enumerate(io,r)?;
        if !io.claim(self.claim){return Err(Error::Active);}
        self.held=true;
        // Keep ownership even on an error, until cleanup is verified.
        let result=(||{
            let s=ChildConfig::prepare(io,c)?;
            self.snapshot=Some(s);
            ChildConfig::verify(io,c)?;
            self.child=Some(c);
            Ok(c)
        })();
        if result.is_err() && self.cleanup(io).is_err(){return Err(Error::Readback);}
        result
    }
    /// Reapply only the already owned, verified configuration; original
    /// snapshot stays intact. Never change D-state or grant bus mastering.
    pub fn reassert_stage5(&mut self,io:&mut impl ConfigIo)->Result<(),Error>{
        let c=self.child.ok_or(Error::Active)?;
        if !self.held||self.snapshot.is_none(){return Err(Error::Active);}
        ChildConfig::verify(io,c)?;
        let rto=io.read(0x40);
        if io.read(4)&0xffff!=2||rto==u32::MAX{return Err(Error::Unsupported);}
        if rto&0xff00!=0{io.write(0x40,rto&!0xff00);}
        let timing=io.read(0x0c);
        io.write(0x0c,(timing&0xffff0000)|PCI_TIMING);
        io.write(0x10,c.bar);
        io.write(4,2);
        ChildConfig::verify(io,c)?;
        if io.read(4)&0xffff!=2{return Err(Error::Readback);}
        Ok(())
    }
    pub fn cleanup(&mut self,io:&mut (impl ConfigIo+Broker))->Result<(),Error>{
        if let Some(s)=&self.snapshot{
            let cmd=io.read(4);
            // If the card was hot-ejected (0xFFFFFFFF), skip child config writes
            // so the caller can still cut 3.3 V socket power and release claims.
            if cmd!=u32::MAX {
                if cmd&4!=0{return Err(Error::Active);}
                s.restore(io)?;
            }
            self.snapshot=None;
            self.child=None;
        }
        if self.held{
            if !io.release(self.claim){return Err(Error::Readback);}
            self.held=false;
        }
        Ok(())
    }
    pub fn child(&self)->Option<Child>{self.child}
    pub fn is_held(&self)->bool{self.held}
}
#[cfg(test)]
mod lease_tests {
    use super::*;
    struct Mock { regs:[u32;64],held:bool,fail_release:bool,ignore_bar:bool }
    impl ConfigIo for Mock{
        fn read(&mut self,o:u8)->u32{self.regs[o as usize/4]}
        fn write(&mut self,o:u8,v:u32){if !(o==0x10 && self.ignore_bar){self.regs[o as usize/4]=if o==4{(self.regs[1]&0xffff0000)|(v&0xffff)}else{v};}}
    }
    impl Broker for Mock{
        fn claim(&mut self,_:Claim)->bool{if self.held{return false;}self.held=true;true}
        fn release(&mut self,_:Claim)->bool{if self.fail_release{return false;}self.held=false;true}
    }
    fn fixture()->Mock{
        let mut m=Mock{regs:[0;64],held:false,fail_release:false,ignore_bar:false};
        m.regs[0]=0x001a168c;m.regs[1]=0x00100000;m.regs[13]=0x44;m.regs[17]=1;m.regs[2]=0x02000001;m
    }
    #[test]fn stage5_reassert_keeps_original_snapshot(){
        let mut m=fixture();let r=crate::slot_resources(0).unwrap();let mut l=ChildLease::new(r.sec_bus);
        assert!(l.reassert_stage5(&mut m).is_err());
        l.setup(&mut m,r).unwrap();let active=m.regs;
        l.reassert_stage5(&mut m).unwrap();assert_eq!(m.regs,active);
        m.regs[1]|=4;let bad=m.regs;assert!(l.reassert_stage5(&mut m).is_err());assert_eq!(m.regs,bad);
        m.regs[1]&=!4;m.regs[16]=0x100;l.reassert_stage5(&mut m).unwrap();assert_eq!(m.regs[16]&0xff00,0);
        l.cleanup(&mut m).unwrap();assert_eq!(m.regs[4],0);assert_eq!(m.regs[1]&7,0);assert!(!m.held);
    }
    #[test]fn active_dma_and_failed_release_pin_claim(){
        let mut m=fixture();let r=crate::slot_resources(0).unwrap();let mut l=ChildLease::new(r.sec_bus);
        assert!(l.setup(&mut m,r).is_ok());
        m.regs[1]|=4;assert_eq!(l.cleanup(&mut m),Err(Error::Active));assert!(l.is_held());
        m.regs[1]&=!4;m.fail_release=true;assert!(l.cleanup(&mut m).is_err());assert!(l.is_held());
        m.fail_release=false;l.cleanup(&mut m).unwrap();assert!(!m.held);
    }
    #[test]fn readback_failure_reverses_setup(){
        let mut m=fixture();m.ignore_bar=true;let r=crate::slot_resources(0).unwrap();let mut l=ChildLease::new(r.sec_bus);
        assert_eq!(l.setup(&mut m,r),Err(Error::Readback));assert!(!l.is_held());assert_eq!(m.regs[1]&7,0);
    }
}

/// Change PCI mastering without echoing W1C status. Both bridge and child
/// must be owned by the registered consumer's provider. A failed enable
/// may have taken effect; callers must execute disable before releasing DMA.
pub fn set_master(io:&mut impl ConfigIo,enable:bool)->Result<(),Error>{
    let cmd=io.read(4);
    if cmd==u32::MAX{return Err(Error::Absent);}
    if enable && cmd&3!=2{return Err(Error::Active);}
    let next=if enable{cmd|4}else{cmd&!4};
    io.write(4,next&0xffff);
    let got=io.read(4);
    if got==u32::MAX||got&4!=next&4{return Err(Error::Readback);}
    Ok(())
}
#[cfg(test)]
mod master_tests{
    use super::*;
    struct Mock(u32,bool);
    impl ConfigIo for Mock{
        fn read(&mut self,_:u8)->u32{self.0}
        fn write(&mut self,_:u8,v:u32){assert_eq!(v>>16,0);if !self.1{self.0=v;}}
    }
    #[test]fn verify_master_and_refuse_absent(){
        let mut m=Mock(0xabcd0002,false);
        set_master(&mut m,true).unwrap();assert_eq!(m.0,6);
        m.1=true;assert_eq!(set_master(&mut m,false),Err(Error::Readback));
        m.1=false;set_master(&mut m,false).unwrap();assert_eq!(m.0,2);
        m.0=u32::MAX;assert_eq!(set_master(&mut m,false),Err(Error::Absent));
    }
}
