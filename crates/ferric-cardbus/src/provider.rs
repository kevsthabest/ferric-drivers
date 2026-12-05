//! Transaction coordinator. Platform implements verified resource audit,
//! mapping and child quiescence. A failed rollback pins the lease.
use crate::{SlotResources, config::{ConfigIo, Snapshot}, lifecycle::{self, Broker, Lease}, power::{self, SocketIo}, resources::Range};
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
    ready: bool,
    child_attempted: bool,
    sibling_attempted: bool,
}
impl Session {
    pub fn new(slot:u8,r:SlotResources,occupied:&[Range],buses:&[u8])->Result<Self,Error> {
        Ok(Self { trace:StartTrace::EMPTY, lease:Lease::new(slot,r,occupied,buses).map_err(|_|Error::Resources)?,
            resources:r,slot,snapshot:None,socket_attempted:false,socket_open:false,ready:false,child_attempted:false,sibling_attempted:false })
    }
    pub fn start(&mut self,io:&mut impl Platform,rev:u8)->Result<u32,Error> {
        self.trace=StartTrace::EMPTY;
        self.trace.phase=1; // resource acquisition
        if self.lease.is_held() { return Err(Error::Busy); }
        // A refusal with a failed rollback still owns resources. Report
        // cleanup, not an ordinary contention failure.
        self.lease.acquire(io).map_err(|e| match e {
            lifecycle::Error::Rollback => Error::Cleanup,
            _ => Error::Resources,
        })?;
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
        self.socket_open=true;
        self.trace.phase=5; // socket power
        let state=power::power_on(io).map_err(|_|Error::Power)?;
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
    pub fn is_held(&self)->bool{self.lease.is_held()}
    pub fn is_ready(&self)->bool{self.ready}
    pub fn consumer_is(&self,id:u16)->bool{self.ready&&self.lease.consumer_is(id)}
}

#[cfg(test)]
mod tests{
 use super::*;
 use crate::{lifecycle::Claim, CB_CBCARD,CB_3VCARD,CB_PWRCYCLE};
 struct Mock{cfg:[u32;64],claims:u8,ctrl:u32,reset:bool,mapped:bool,child:bool,fail_open:bool,fail_child:bool,fail_close:bool,valid_socket:bool,
  child_busy:bool,fail_release_child:bool,child_releases:u32,
  claim_limit:u8, fail_release_at:Option<u8>, hardware_calls:usize,
  held_order:[Option<Claim>;4],
 }
 impl Broker for Mock{
  fn claim(&mut self,claim:Claim)->bool{
   if self.claims==self.claim_limit{return false;}
   self.held_order[usize::from(self.claims)]=Some(claim);self.claims+=1;true
  }
  fn release(&mut self,claim:Claim)->bool{
   assert!(!self.mapped&&!self.child);
   if self.fail_release_at==Some(self.claims){return false;}
   self.claims-=1;
   assert_eq!(self.held_order[usize::from(self.claims)].take(),Some(claim),
       "claims must be released in reverse order");
   true
  }
 }
 impl ConfigIo for Mock{
  fn read(&mut self,o:u8)->u32{self.hardware_calls+=1;self.cfg[o as usize/4]}
  fn write(&mut self,o:u8,v:u32){self.hardware_calls+=1;self.cfg[o as usize/4]=v;}
 }
 impl SocketIo for Mock{
  fn state(&mut self)->u32{self.hardware_calls+=1;CB_CBCARD|CB_3VCARD|CB_PWRCYCLE}
  fn control(&mut self)->u32{self.hardware_calls+=1;self.ctrl}
  fn set_control(&mut self,v:u32){self.hardware_calls+=1;self.ctrl=v;}
  fn set_reset(&mut self,v:bool)->bool{self.hardware_calls+=1;self.reset=v;true}
  fn mask_events(&mut self){self.hardware_calls+=1;}
  fn clear_events(&mut self){self.hardware_calls+=1;}
  fn disable_exca_power(&mut self){self.hardware_calls+=1;}
  fn force(&mut self,_:u32){self.hardware_calls+=1;}
  fn delay_ms(&mut self,_:u32)->bool{self.hardware_calls+=1;true}
 }
 impl Platform for Mock{
  fn open_socket(&mut self,_:u32)->bool{self.hardware_calls+=1;assert_eq!(self.claims,4);self.mapped=true;!self.fail_open}
  fn validate_socket(&mut self)->bool{self.hardware_calls+=1;self.valid_socket}
  fn close_socket(&mut self)->bool{self.hardware_calls+=1;if self.fail_close{return false;}self.mapped=false;true}
  fn child_idle(&mut self)->bool{self.hardware_calls+=1;!self.child_busy}
  fn prepare_child(&mut self)->bool{self.hardware_calls+=1;self.child=true;!self.fail_child}
  fn release_child(&mut self)->bool{
    self.hardware_calls+=1;self.child_releases+=1;
    if self.fail_release_child{return false;}
    self.child=false;true
   }
  fn isolate_sibling(&mut self)->bool{self.hardware_calls+=1;true}
  fn restore_sibling(&mut self)->bool{self.hardware_calls+=1;true}
  fn reassert_memory_after_power(&mut self)->bool{self.hardware_calls+=1;true}
 }
 fn fixture()->Mock{
  let mut m=Mock{cfg:[0;64],claims:0,ctrl:0,reset:false,mapped:false,child:false,fail_open:false,fail_child:false,fail_close:false,valid_socket:true,
   child_busy:false,fail_release_child:false,child_releases:0,
   claim_limit:u8::MAX,fail_release_at:None,hardware_calls:0,held_order:[None;4]};
  m.cfg[0]=0x06171179;m.cfg[1]=7;m.cfg[2]=0x06070032;m.cfg[6]=0x00030300;m.cfg[15]=0x1ff;m
 }
 fn session()->Session{Session::new(0,crate::slot_resources(0).unwrap(),&[],&[]).unwrap()}
 #[test]fn every_broker_contention_stops_before_hardware_access(){
  for failed_claim in 0..4 {
   let mut m=fixture();let mut s=session();m.claim_limit=failed_claim;
   assert_eq!(s.start(&mut m,0x32),Err(Error::Resources));
   assert_eq!(s.start_trace().phase,1);
   assert_eq!(m.hardware_calls,0);
   assert!(m.held_order.iter().all(Option::is_none));
   assert_eq!(m.claims,0);
   assert!(!s.is_ready()&&!s.is_held());
  }
 }
 #[test]fn failed_claim_rollback_retains_only_unreleased_claims(){
  for failed_claim in 1..4 {
   for retained in 1..=failed_claim {
    let mut m=fixture();let mut s=session();
    m.claim_limit=failed_claim;m.fail_release_at=Some(retained);
    assert_eq!(s.start(&mut m,0x32),Err(Error::Cleanup));
    assert_eq!(s.start_trace().phase,1);
    assert_eq!(m.claims,retained);
    assert_eq!(m.held_order.iter().flatten().count(),usize::from(retained));
    assert!(s.is_held()&&!s.is_ready());
    assert_eq!(s.attach(0xfd0a),Err(Error::Consumer));
    assert_eq!(s.start(&mut m,0x32),Err(Error::Busy));
    m.fail_release_at=None;
    s.stop(&mut m).unwrap();
    assert!(m.held_order.iter().all(Option::is_none));
    assert_eq!(m.claims,0);
    assert_eq!(m.hardware_calls,0);
    assert!(!s.is_held());
   }
  }
 }
 #[test]fn successful_session_and_consumer_pin(){
  let mut m=fixture();let initial=m.cfg;let mut s=session();
  assert!(s.start(&mut m,0x32).is_ok());assert!(m.mapped&&m.child);
  assert_eq!(s.start_trace().phase,7);assert_eq!(s.start_trace().timing&0xffff,0xa808);
  s.attach(0xfd0a).unwrap();
  let calls=m.hardware_calls;
  assert_eq!(s.stop(&mut m),Err(Error::Consumer));
  assert_eq!(m.hardware_calls,calls);
  assert_eq!(m.child_releases,0);
  assert!(s.consumer_is(0xfd0a)&&m.child&&m.mapped);
  assert_eq!(m.claims,4);
  s.detach(0xfd0a).unwrap();s.stop(&mut m).unwrap();
  assert_eq!(m.cfg,initial);assert_eq!(m.claims,0);assert!(!s.is_held());
 }
 #[test]fn child_cleanup_refusal_pins_power_mapping_and_claims(){
  for child_busy in [false,true]{
   let mut m=fixture();let initial=m.cfg;let mut s=session();
   s.start(&mut m,0x32).unwrap();
   let active=m.cfg;let power=m.ctrl;
   m.child_busy=child_busy;m.fail_release_child=!child_busy;
   assert_eq!(s.stop(&mut m),Err(Error::Cleanup));
   assert!(s.is_held()&&!s.is_ready()&&m.child&&m.mapped);
   assert_eq!(m.cfg,active);
   assert_eq!(m.ctrl,power);
   assert_eq!(m.claims,4);
   assert_eq!(m.child_releases,if child_busy{0}else{1});
   assert_eq!(s.attach(0xfd0a),Err(Error::Consumer));
   assert_eq!(s.start(&mut m,0x32),Err(Error::Busy));

   // Only an explicit cleanup, after the refusal is resolved, may close it.
   m.child_busy=false;m.fail_release_child=false;
   s.stop(&mut m).unwrap();
   assert_eq!(m.cfg,initial);
   assert_eq!(m.claims,0);
   assert!(!s.is_held()&&!m.child&&!m.mapped);
  }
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
}
