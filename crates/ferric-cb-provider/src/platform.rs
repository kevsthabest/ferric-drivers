//! Jemm platform adapter for the CardBus transaction coordinator.
//! Activation is restricted to explicitly supplied, audited resource layouts.
use ferric_cardbus::{config::ConfigIo, lifecycle::{Broker,Claim}, power::SocketIo, provider::Platform, SlotResources, TOPIC95_PCI_DEV, CB_BRIDGE_CRST};
use ferric_hw::pci::{read32,write32};
use ferric_cardbus::child::{ChildLease,Child};

struct ChildIo(u8);
impl ConfigIo for ChildIo {
    fn read(&mut self,o:u8)->u32{unsafe{read32(self.0,0,0,o)}}
    fn write(&mut self,o:u8,v:u32){unsafe{write32(self.0,0,0,o,v)}}
}
impl Broker for ChildIo {
    fn claim(&mut self,c:Claim)->bool{unsafe{cb_claim(c.kind,c.a,c.b)==0}}
    fn release(&mut self,c:Claim)->bool{unsafe{cb_unclaim(c.kind,c.a,c.b)==0}}
}

#[cfg(not(test))]
unsafe extern "C" {
    fn cb_claim(kind:u32,a:u32,b:u32)->u32;
    fn cb_unclaim(kind:u32,a:u32,b:u32)->u32;
    fn cb_map(phys:u32,pages:u32)->u32;
    fn cb_unmap(linear:u32)->u32;
    #[cfg(target_arch="x86")]
    fn cb_yield();
}
#[cfg(test)]
unsafe fn cb_claim(_:u32,_:u32,_:u32)->u32{1}
#[cfg(test)]
unsafe fn cb_unclaim(_:u32,_:u32,_:u32)->u32{1}
#[cfg(test)]
unsafe fn cb_map(_:u32,_:u32)->u32{0}
#[cfg(test)]
unsafe fn cb_unmap(_:u32)->u32{0}
#[cfg(all(test,target_arch="x86"))]
unsafe fn cb_yield() {}

pub struct Hardware { slot:u8, resources:SlotResources, linear:u32, child:ChildLease }
impl Hardware {
    pub fn new(slot:u8,resources:SlotResources)->Self{Self{slot,resources,linear:0,child:ChildLease::new(resources.sec_bus)}}
    pub fn mapped(&self)->u32{self.linear}
    /// Gate D DMA gate: toggles only the child's Bus Master bit.
    /// Under C4.12 the bridge stays at command 6 (MEM + CardBus mastering)
    /// for the entire active session so host MMIO reads continue to forward
    /// to the card; clearing bridge bit 2 here would break ATH5K probe,
    /// shutdown SREV verification, and subsequent memory_only() checks.
    pub fn set_dma_master(&mut self,enable:bool)->bool{
        use ferric_cardbus::child::set_master;
        let mut child=ChildIo(self.resources.sec_bus);
        if enable {
            if self.child.child().is_none()||!bridge_forwards_cardbus(self.read(4))||child.read(0)!=0x001a168c{return false;}
            set_master(&mut child,true).is_ok()
        }else{
            set_master(&mut child,false).is_ok()
        }
    }
    /// Gate C decode contract: the bridge runs memory + CardBus mastering
    /// (command 6 — the ToPIC97 specification makes the bridge's Bus Master
    /// bit the ability to drive forwarded accesses onto the CardBus), while
    /// the child stays memory-only (command 2). The child's Bus Master bit
    /// remains the DMA gate and is only moved by the dma_master service.
    pub fn memory_only(&self)->bool{
        let bridge=unsafe{read32(0,TOPIC95_PCI_DEV,self.slot,4)};
        let id=unsafe{read32(self.resources.sec_bus,0,0,0)};
        let child=unsafe{read32(self.resources.sec_bus,0,0,4)};
        let sibling=unsafe{read32(self.resources.sec_bus,0,1,0)};
        let sibling_cmd=unsafe{read32(self.resources.sec_bus,0,1,4)};
        let sibling_ok=sibling==u32::MAX || (sibling==0xff96168c && sibling_cmd!=u32::MAX && sibling_cmd&7==0);
        bridge_forwards_cardbus(bridge) && id==0x001a168c && child&7==2 && sibling_ok
    }
    pub fn reassert_stage5(&mut self)->bool{
        let r=self.resources;
        let d=ferric_cardbus::decode_socket_state(self.socket_state());
        if self.slot!=0||self.linear==0||!d.card_present||!d.is_cardbus||!d.supports_3v3
            ||self.socket_control()!=ferric_cardbus::CB_SC_VCC_3V||!self.memory_only(){return false;}
        if ferric_cardbus::config::reassert_memory_window(self,r).is_err(){return false;}
        self.child.reassert_stage5(&mut ChildIo(r.sec_bus)).is_ok() && delay(10) && self.memory_only()
    }
    pub fn child(&self)->Option<Child>{self.child.child()}
    pub fn socket_state(&self)->u32{self.r32(8)}
    pub fn socket_control(&self)->u32{self.r32(0x10)}
    fn r32(&self,off:usize)->u32 {
        if self.linear==0{return u32::MAX;}
        unsafe{core::ptr::read_volatile((self.linear as usize+off) as *const u32)}
    }
    fn w32(&self,off:usize,value:u32){
        if self.linear!=0{unsafe{core::ptr::write_volatile((self.linear as usize+off) as *mut u32,value)};let _=self.r32(off);}
    }
    fn w8(&self,off:usize,value:u8){
        // Match the integrated Ferric ExCA write/read ordering. A same-byte
        // volatile read drains a posted write before the next socket access;
        // it is not a claim that every register bit is writable.
        if self.linear!=0 {
            let addr=(self.linear as usize+off) as *mut u8;
            unsafe{core::ptr::write_volatile(addr,value);let _=core::ptr::read_volatile(addr);}
        }
    }
}
impl ConfigIo for Hardware {
    fn read(&mut self,o:u8)->u32{unsafe{read32(0,TOPIC95_PCI_DEV,self.slot,o)}}
    fn write(&mut self,o:u8,v:u32){unsafe{write32(0,TOPIC95_PCI_DEV,self.slot,o,v)}}
}
impl Broker for Hardware {
    fn claim(&mut self,c:Claim)->bool{unsafe{cb_claim(c.kind,c.a,c.b)==0}}
    fn release(&mut self,c:Claim)->bool{unsafe{cb_unclaim(c.kind,c.a,c.b)==0}}
}
impl SocketIo for Hardware {
    fn state(&mut self)->u32{self.r32(8)}
    fn control(&mut self)->u32{self.r32(0x10)}
    fn set_control(&mut self,v:u32){self.w32(0x10,v)}
    fn set_reset(&mut self,asserted:bool)->bool{
        let v=self.read(0x3c);if v==u32::MAX{return false;}
        let mask=u32::from(CB_BRIDGE_CRST)<<16;
        self.write(0x3c,if asserted{v|mask}else{v&!mask});
        let got=self.read(0x3c);got!=u32::MAX && (got&mask!=0)==asserted
    }
    fn event_mask(&mut self)->u32{self.r32(4)}
    fn set_event_mask(&mut self,value:u32){self.w32(4,value&0x0f)}
    // ToPIC97 §13.1 defines D3:D0 as the W1C event bits.
    fn clear_events(&mut self){self.w32(0,0x0f)}
    fn disable_exca_power(&mut self){for o in [0x802,0x816]{self.w8(o,0)}}
    fn force(&mut self,v:u32){self.w32(0xc,v)}
    fn delay_ms(&mut self,ms:u32)->bool{delay(ms)}
    fn historical_unpowered_reset_order(&mut self)->bool{
        self.slot==0 && self.resources.sec_bus==2 && self.resources.bar0_phys==0xf7e00000
            && self.resources.mem0_base==0xf7d00000 && self.resources.mem0_limit==0xf7dff000
            && self.resources.irq_line==11 && self.linear!=0 && self.read(0)==0x06171179
            && self.read(8)==0x06070032 && self.read(4)&0xffff==2
            && unsafe{read32(0,0,0,0)}==0x164410b9
    }
}
impl Platform for Hardware {
    fn reassert_memory_after_power(&mut self)->bool{
        let r=self.resources;
        let d=ferric_cardbus::decode_socket_state(self.socket_state());
        self.slot==0 && self.linear!=0 && d.card_present && d.is_cardbus && d.supports_3v3
            && self.socket_control()==ferric_cardbus::CB_SC_VCC_3V
            && unsafe{read32(r.sec_bus,0,0,0)}==0x001a168c
            && unsafe{read32(r.sec_bus,0,0,4)}&7==0
            && ferric_cardbus::config::reassert_memory_window(self,r).is_ok()
    }
    fn open_socket(&mut self,physical:u32)->bool{
        if self.linear!=0 || physical!=self.resources.bar0_phys{return false;}
        let cmd=self.read(4);if cmd==u32::MAX{return false;}
        if !set_socket_command(self,cmd,2){return false;}
        self.linear=unsafe{cb_map(physical,1)};
        self.linear!=0
    }
    fn validate_socket(&mut self)->bool{
        // 81E is shared between both sockets and must remain untouched.
        // 802 and the writable bits of 816 are cleared during sequencing.
        if self.linear==0{return false;}
        let read = |off:usize| unsafe{
            core::ptr::read_volatile((self.linear as usize+off) as *const u8)
        };
        ferric_cardbus::power::exca_baseline_safe(read(0x802),read(0x816),read(0x81e))
    }
    fn close_socket(&mut self)->bool{
        let cmd=self.read(4);if cmd==u32::MAX{return false;}
        if !set_socket_command(self,cmd,0){return false;}
        if self.linear!=0 {
            if unsafe{cb_unmap(self.linear)}==0{return false;}
            self.linear=0;
        }
        true
    }
    fn prepare_child(&mut self)->bool{
        self.child.setup(&mut ChildIo(self.resources.sec_bus),self.resources).is_ok() && self.memory_only()
    }
    fn release_child(&mut self)->bool{
        self.child.cleanup(&mut ChildIo(self.resources.sec_bus)).is_ok()
    }
    fn child_idle(&mut self)->bool{
        // No consumer may be attached here. Refuse if the child still masters
        // or the bridge's memory window is no longer accessible. Bridge bit 2
        // provides C4.12 forwarding (command 6); it is not the child DMA gate.
        // Command 2 is valid on the rollback path before forwarding is enabled.
        let bridge=self.read(4);
        let cmd=unsafe{read32(self.resources.sec_bus,0,0,4)};
        child_idle_regs(bridge,cmd,self.child.is_held())
    }
}
fn set_socket_command(io:&mut impl ConfigIo,command_status:u32,command:u16)->bool{
    // Offset 04h shares a dword with W1C PCI Status. Write zeros to the
    // status half and preserve unrelated bits in the command half.
    let next=(command_status as u16&!7)|command;
    io.write(4,u32::from(next));
    let got=io.read(4);
    got!=u32::MAX && got&7==u32::from(command)
}
fn bridge_forwards_cardbus(bridge:u32)->bool{bridge&7==6}
fn child_idle_regs(bridge:u32,child_cmd:u32,child_held:bool)->bool{
    if !matches!(bridge&7,2|6){return false;}
    // If no child lease was acquired, absence is expected during
    // power-on failure. A held child may not disappear silently.
    (child_cmd==u32::MAX&&!child_held)||(child_cmd!=u32::MAX&&child_cmd&4==0)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn c412_forwarding_and_teardown_accept_only_their_documented_bridge_states(){
        for bits in 0..8{
            let bridge=0x0490_0000|bits;
            assert_eq!(bridge_forwards_cardbus(bridge),bits==6,"command {bits}");
            assert_eq!(child_idle_regs(bridge,0x0290_0002,true),matches!(bits,2|6),"command {bits}");
        }
        assert!(!bridge_forwards_cardbus(u32::MAX));
    }

    #[test]
    fn socket_open_close_preserve_status_and_unrelated_command_bits(){
        struct PciCommand(u32);
        impl ConfigIo for PciCommand{
            fn read(&mut self,offset:u8)->u32{assert_eq!(offset,4);self.0}
            fn write(&mut self,offset:u8,value:u32){
                assert_eq!(offset,4);
                assert_eq!(value>>16,0,"must never echo W1C bits");
                self.0=(self.0&!value&0xffff_0000)|(value&0xffff);
            }
        }
        let mut bridge=PciCommand(0xf900_0140);
        let start=bridge.0;
        assert!(set_socket_command(&mut bridge,start,2));
        assert_eq!(bridge.0,0xf900_0142);
        let opened=bridge.0;
        assert!(set_socket_command(&mut bridge,opened,0));
        assert_eq!(bridge.0,start);
    }

    #[test]
    fn child_idle_accepts_c412_bridge_command_6_with_memory_only_child(){
        // C4.12 active state: bridge=6 (MEM+CardBus master), child=2 (MEM only).
        assert!(child_idle_regs(0x0490_0006, 0x0290_0002, true));
        // Pre-reassert / rollback state: bridge=2, no child held.
        assert!(child_idle_regs(0x0490_0002, u32::MAX, false));
        // Child still mastering must be refused.
        assert!(!child_idle_regs(0x0490_0006, 0x0290_0006, true));
        // Held child disappearing silently must be refused.
        assert!(!child_idle_regs(0x0490_0006, u32::MAX, true));
        // Bridge absent or I/O decode enabled must be refused.
        assert!(!child_idle_regs(u32::MAX, 0x0290_0002, true));
        assert!(!child_idle_regs(0x0490_0007, 0x0290_0002, true));
    }
}
#[cfg(target_arch="x86")]
fn delay(ms:u32)->bool{
    // PIT channel 0 mode 3 counts down by two. Reject implausibly large
    // deltas at the mode-3 reload boundary; undercount is safe.
    fn sample()->u16{let lo:u8;let hi:u8;unsafe{core::arch::asm!("out 0x43, al","in al, 0x40",inout("al") 0u8=>lo,options(nomem,nostack));core::arch::asm!("in al, 0x40",out("al") hi,options(nomem,nostack));}u16::from(lo)|(u16::from(hi)<<8)}
    let target=ms.saturating_mul(2387);let mut elapsed=0u32;let mut prev=sample();
    let mut last_yield=0;
    for _ in 0..ms.saturating_mul(200_000).max(200_000){
        let now=sample();let delta=prev.wrapping_sub(now);
        if delta<0x8000{elapsed=elapsed.saturating_add(u32::from(delta));}
        // Open a Jemm-managed IRQ window approximately every millisecond.
        // Do not yield with a PCI config transaction or PIT latch half read.
        if elapsed-last_yield>=2387 {
            unsafe{cb_yield();}
            last_yield=elapsed;
        }
        if elapsed>=target{return true;}prev=now;
    }
    false
}
#[cfg(not(target_arch="x86"))]
fn delay(_:u32)->bool{false}
