//! Transaction coordinator. Platform implements verified resource audit,
//! mapping and child quiescence. A failed rollback pins the lease.
use crate::{SlotResources, config::{ConfigIo, Snapshot}, lifecycle::{Broker, Lease}, power::{self, SocketIo}, resources::Range};
pub trait Platform: Broker + ConfigIo + SocketIo {
    /// Map socket and enable bridge memory decode, never child bus mastering.
    fn open_socket(&mut self, physical: u32) -> bool;
    /// Validate the mapped socket before any power or ExCA writes.
    fn validate_socket(&mut self) -> bool;
    /// Disable decoding and unmap, retryable. Must handle partial open.
    fn close_socket(&mut self) -> bool;
    /// Validate child is quiescent before power removal.
    fn child_idle(&mut self) -> bool;
    /// Prepare and release the bridge-owned child claim, with retryable cleanup.
    fn prepare_child(&mut self) -> bool;
    fn release_child(&mut self) -> bool;
    fn isolate_sibling(&mut self)->bool{true}
    fn restore_sibling(&mut self)->bool{true}
    fn reassert_memory_after_power(&mut self)->bool{true}
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error { Busy, Resources, Config, Mapping, Power, Consumer, Cleanup }
/// Last start attempt, captured before rollback. No privileged addresses.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StartTrace {
    pub phase:u32,
    pub timing:u32,
    pub buses:u32,
    pub command:u32,
}
impl StartTrace {
    pub const EMPTY:Self=Self{phase:0,timing:u32::MAX,buses:u32::MAX,command:u32::MAX};
}
pub struct Session {
    trace: StartTrace,
    lease: Lease,
    resources: SlotResources,
    slot:u8,
    snapshot: Option<Snapshot>,
    socket_attempted: bool,
    socket_open: bool,
    event_mask: Option<u32>,
    ready: bool,
    child_attempted: bool,
    sibling_attempted: bool,
}
impl Session {
    pub fn new(slot:u8,r:SlotResources,occupied:&[Range],buses:&[u8])->Result<Self,Error> {
        Ok(Self { trace:StartTrace::EMPTY, lease:Lease::new(slot,r,occupied,buses).map_err(|_|Error::Resources)?,
            resources:r,slot,snapshot:None,socket_attempted:false,socket_open:false,event_mask:None,ready:false,child_attempted:false,sibling_attempted:false })
    }
    pub fn start(&mut self,io:&mut impl Platform,rev:u8)->Result<u32,Error> {
        self.trace=StartTrace::EMPTY;
        self.trace.phase=1; // resource acquisition
        if self.lease.is_held() { return Err(Error::Busy); }
        self.lease.acquire(io).map_err(|_|Error::Resources)?;
        let result=self.start_claimed(io,self.resources,rev);
        match result {
            Ok(s)=>{self.ready=true;Ok(s)}
            Err(e)=>if self.stop(io).is_ok(){Err(e)}else{Err(Error::Cleanup)},
        }
    }
    fn start_claimed(&mut self,io:&mut impl Platform,r:SlotResources,rev:u8)->Result<u32,Error> {
        self.trace.phase=2; // snapshot
        self.snapshot=Some(Snapshot::capture_dynabook(io,self.slot).map_err(|_|Error::Config)?);
        self.sibling_attempted=true;
        if !io.isolate_sibling(){return Err(Error::Resources);}
        self.trace.phase=3; // bridge stage/readback
        let staged=self.snapshot.as_ref().ok_or(Error::Config)?.stage(io,r,rev);
        self.trace.timing=io.read(0x0c);
        self.trace.buses=io.read(0x18);
        self.trace.command=io.read(4);
        staged.map_err(|_|Error::Config)?;
        self.trace.phase=4; // socket mapping
        self.socket_attempted=true;
        if !io.open_socket(r.bar0_phys){return Err(Error::Mapping);}
        if !io.validate_socket(){return Err(Error::Mapping);}
        let mask = io.event_mask();
        if mask == u32::MAX || io.control() != 0 || io.state() == u32::MAX {
            return Err(Error::Power);
        }
        self.event_mask = Some(mask & power::EVENT_MASK_BITS);
        self.socket_open=true;
        self.trace.phase=5; // socket power
        let state = match power::power_on(io) {
            Ok(state) => state,
            Err(power::Error::Baseline) => {
                // No socket writes took place. Only unwind the mapping.
                self.socket_open = false;
                self.event_mask = None;
                return Err(Error::Power);
            }
            Err(_) => return Err(Error::Power),
        };
        self.trace.phase=6; // child preparation
        if !io.reassert_memory_after_power(){return Err(Error::Config);}
        self.child_attempted=true;
        if !io.prepare_child(){return Err(Error::Resources);}
        self.trace.phase=7; // ready
        Ok(state)
    }
    pub fn start_trace(&self)->StartTrace{self.trace}
    pub fn attach(&mut self,id:u16)->Result<(),Error> {
        if !self.ready{return Err(Error::Consumer);}
        self.lease.attach_consumer(id).map_err(|_|Error::Consumer)
    }
    pub fn detach(&mut self,id:u16)->Result<(),Error>{
        self.lease.detach_consumer(id).map_err(|_|Error::Consumer)
    }
    pub fn stop(&mut self,io:&mut impl Platform)->Result<(),Error> {
        if self.lease.has_consumer(){return Err(Error::Consumer);}
        self.ready=false;
        if self.child_attempted {
            if !io.child_idle() || !io.release_child(){return Err(Error::Cleanup);}
            self.child_attempted=false;
        }
        if self.socket_open {
            if !io.child_idle(){return Err(Error::Cleanup);}
            power::power_off(io).map_err(|_|Error::Cleanup)?;
            // The accepted baseline is zero for every writable ExCA control
            // touched by this transaction. Keep the lease if readback differs.
            if !io.validate_socket(){return Err(Error::Cleanup);}
            self.socket_open=false;
        }
        if let Some(mask) = self.event_mask {
            if !power::write_event_mask(io, mask) { return Err(Error::Cleanup); }
            self.event_mask = None;
        }
        if self.socket_attempted {
            if !io.close_socket(){return Err(Error::Cleanup);}
            self.socket_attempted=false;
        }
        if let Some(s)=&self.snapshot {
            s.restore(io).map_err(|_|Error::Cleanup)?;
            self.snapshot=None;
        }
        if self.sibling_attempted {
            if !io.restore_sibling(){return Err(Error::Cleanup);}
            self.sibling_attempted=false;
        }
        self.lease.release(io).map_err(|_|Error::Cleanup)
    }
    /// A failed reassertion invalidates readiness without releasing any lease.
    pub fn invalidate(&mut self) { self.ready = false; }
    pub fn is_held(&self)->bool{self.lease.is_held()}
    pub fn is_ready(&self)->bool{self.ready}
    pub fn consumer_is(&self,id:u16)->bool{self.ready&&self.lease.consumer_is(id)}
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::{lifecycle::Claim, CB_CBCARD,CB_3VCARD,CB_PWRCYCLE};
 struct Mock{cfg:[u32;64],claims:u8,ctrl:u32,mask:u32,refuse_mask:Option<u32>,reset:bool,mapped:bool,child:bool,fail_open:bool,fail_child:bool,fail_close:bool,valid_socket:bool}
 impl Broker for Mock{
  fn claim(&mut self,_:Claim)->bool{self.claims+=1;true}
  fn release(&mut self,_:Claim)->bool{assert!(!self.mapped&&!self.child);self.claims-=1;true}
 }
 impl ConfigIo for Mock{
  fn read(&mut self,o:u8)->u32{self.cfg[o as usize/4]}
  fn write(&mut self,o:u8,v:u32){self.cfg[o as usize/4]=v;}
 }
 impl SocketIo for Mock{
  fn state(&mut self)->u32{CB_CBCARD|CB_3VCARD|CB_PWRCYCLE}
  fn control(&mut self)->u32{self.ctrl}
  fn set_control(&mut self,v:u32){self.ctrl=v;}
  fn set_reset(&mut self,v:bool)->bool{self.reset=v;true}
  fn event_mask(&mut self)->u32{self.mask}
  fn set_event_mask(&mut self,value:u32){if self.refuse_mask!=Some(value){self.mask=value;}}
  fn clear_events(&mut self){}
  fn disable_exca_power(&mut self){}
  fn force(&mut self,_:u32){}
  fn delay_ms(&mut self,_:u32)->bool{true}
 }
 impl Platform for Mock{
  fn open_socket(&mut self,_:u32)->bool{assert_eq!(self.claims,4);self.mapped=true;!self.fail_open}
  fn validate_socket(&mut self)->bool{self.valid_socket}
  fn close_socket(&mut self)->bool{if self.fail_close{return false;}self.mapped=false;true}
  fn child_idle(&mut self)->bool{true}
  fn prepare_child(&mut self)->bool{self.child=true;!self.fail_child}
  fn release_child(&mut self)->bool{self.child=false;true}
 }
 fn fixture()->Mock{
  let mut m=Mock{cfg:[0;64],claims:0,ctrl:0,mask:0x06,refuse_mask:None,reset:false,mapped:false,child:false,fail_open:false,fail_child:false,fail_close:false,valid_socket:true};
  m.cfg[0]=0x06171179;m.cfg[1]=7;m.cfg[2]=0x06070032;m.cfg[6]=0x00030300;m.cfg[15]=0x1ff;m
 }
 fn session()->Session{Session::new(0,crate::slot_resources(0).unwrap(),&[],&[]).unwrap()}
 #[test]fn successful_session_and_consumer_pin(){
  let mut m=fixture();let initial=m.cfg;let mut s=session();
  assert!(s.start(&mut m,0x32).is_ok());assert!(m.mapped&&m.child);
  assert_eq!(s.start_trace().phase,7);assert_eq!(s.start_trace().timing&0xffff,0xa808);
  s.attach(0xfd0a).unwrap();assert_eq!(s.stop(&mut m),Err(Error::Consumer));
  s.detach(0xfd0a).unwrap();s.stop(&mut m).unwrap();
  assert_eq!(m.cfg,initial);assert_eq!(m.claims,0);assert!(!s.is_held());
 }
 #[test]fn partial_map_and_child_failures_restore(){
  for child in [false,true]{
   let mut m=fixture();let initial=m.cfg;m.fail_open=!child;m.fail_child=child;let mut s=session();
   assert!(s.start(&mut m,0x32).is_err());assert_eq!(m.cfg,initial);
   assert_eq!(s.start_trace().phase,if child{6}else{4});assert_eq!(s.start_trace().buses,0xb0020200);
   assert_eq!(m.claims,0);assert!(!m.mapped&&!m.child&&!s.is_held());
  }
 }
 #[test]fn invalid_socket_refuses_power_and_releases_mapping(){
  let mut m=fixture();m.valid_socket=false;let initial=m.cfg;let mut s=session();
  assert_eq!(s.start(&mut m,0x32),Err(Error::Mapping));
  assert_eq!(m.ctrl,0);assert!(!m.mapped);assert_eq!(m.cfg,initial);
  assert_eq!(m.claims,0);assert!(!s.is_held());
 }
 #[test]fn changed_exca_control_pins_mapping_and_claims(){
  let mut m=fixture();let mut s=session();assert!(s.start(&mut m,0x32).is_ok());
  m.valid_socket=false;
  assert_eq!(s.stop(&mut m),Err(Error::Cleanup));
  assert!(s.is_held());assert!(m.mapped);assert_eq!(m.claims,4);
  m.valid_socket=true;s.stop(&mut m).unwrap();
  assert!(!s.is_held());assert!(!m.mapped);assert_eq!(m.claims,0);
 }
 #[test]fn failed_rollback_retains_claims_until_retry(){
  let mut m=fixture();let initial=m.cfg;m.fail_open=true;m.fail_close=true;let mut s=session();
  assert_eq!(s.start(&mut m,0x32),Err(Error::Cleanup));assert!(s.is_held());assert_eq!(m.claims,4);
  m.fail_close=false;s.stop(&mut m).unwrap();assert_eq!(m.cfg,initial);assert_eq!(m.claims,0);
 }

  #[test]
  fn refuses_powered_socket_without_changing_its_rail_or_mask() {
      let mut m = fixture();
      let initial = m.cfg;
      m.ctrl = crate::CB_SC_VCC_3V;
      let mut session = session();
      assert_eq!(session.start(&mut m, 0x32), Err(Error::Power));
      assert_eq!(m.ctrl, crate::CB_SC_VCC_3V);
      assert_eq!(m.mask, 0x06);
      assert!(!m.reset && !m.mapped && !session.is_held());
      assert_eq!(m.cfg, initial);
  }

  #[test]
  fn mask_restore_failure_keeps_mapping_and_lease_until_retry() {
      let mut m = fixture();
      let mut session = session();
      session.start(&mut m, 0x32).unwrap();
      assert_eq!(m.mask, 0x09);
      m.refuse_mask = Some(0x06);
      assert_eq!(session.stop(&mut m), Err(Error::Cleanup));
      assert!(session.is_held() && m.mapped);
      m.refuse_mask = None;
      session.stop(&mut m).unwrap();
      assert_eq!(m.mask, 0x06);
      assert!(!session.is_held() && !m.mapped);
  }

  #[test]
  fn invalidated_ready_session_refuses_consumers_and_can_clean_up() {
      let mut m = fixture();
      let mut session = session();
      session.start(&mut m, 0x32).unwrap();
      session.invalidate();
      assert_eq!(session.attach(0xfd0a), Err(Error::Consumer));
      assert!(session.is_held());
      session.stop(&mut m).unwrap();
      assert!(!session.is_held());
  }
}
