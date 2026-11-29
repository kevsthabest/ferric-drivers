//! Diagnostic-only MMIO observation, without extra writes or polling.
//! Version 2 identifies the unconditional initial register sampling build.
//! Counters and last operation describe the probe, not ancillary samples.
use ferric_ath5k::registers::RegisterIo;
#[repr(C)]
#[derive(Clone,Copy)]
pub struct Trace {
 pub version:u32,pub sleep_initial:u32,pub pcicfg_initial:u32,pub reset_initial:u32,
 pub last_read_offset:u32,pub last_read_value:u32,pub last_write_offset:u32,pub last_write_value:u32,
 pub timer_failed:u32,pub reads:u32,pub writes:u32,
}
impl Trace{pub const ZERO:Self=Self{version:2,sleep_initial:u32::MAX,pcicfg_initial:u32::MAX,reset_initial:u32::MAX,last_read_offset:u32::MAX,last_read_value:u32::MAX,last_write_offset:u32::MAX,last_write_value:u32::MAX,timer_failed:0,reads:0,writes:0};}
const _:()=assert!(core::mem::size_of::<Trace>()==44);
pub struct Observed<'a,T>{pub inner:T,pub trace:&'a mut Trace}
impl<T:RegisterIo> RegisterIo for Observed<'_,T>{
 fn read(&mut self,o:usize)->u32{let v=self.inner.read(o);self.trace.last_read_offset=o as u32;self.trace.last_read_value=v;self.trace.reads=self.trace.reads.saturating_add(1);v}
 fn write(&mut self,o:usize,v:u32){self.trace.last_write_offset=o as u32;self.trace.last_write_value=v;self.trace.writes=self.trace.writes.saturating_add(1);self.inner.write(o,v)}
 fn delay_ms(&mut self,ms:u32)->bool{let ok=self.inner.delay_ms(ms);if !ok{self.trace.timer_failed=ms;}ok}
}

/// Independent mapping result: 0 not attempted, 1 map failed, 2 read and freed,
/// 3 read but cleanup retained. All values are physical-device observations.
#[repr(C)]
#[derive(Clone,Copy)]
pub struct MapTrace {
    pub version:u32,pub status:u32,pub full_srev:u32,pub single_srev:u32,
}
impl MapTrace {
    pub const ZERO:Self=Self{version:1,status:0,full_srev:u32::MAX,single_srev:u32::MAX};
}
const _:()=assert!(core::mem::size_of::<MapTrace>()==16);
