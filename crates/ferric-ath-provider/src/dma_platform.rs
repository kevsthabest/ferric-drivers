//! Resident VDMAD adapter. The PCI-drain qualification flag is deliberately
//! false until real ToPIC95 teardown has been validated.
use ferric_ath5k::{dma::{Region,initialize_rx,WIFI_DMA_SIZE},dma_lease::DmaPlatform,engine,radio,registers::RegisterIo};
use crate::{ath_cb_master,registers::Mmio};
pub struct Platform{pub slot:u32,pub mmio:Mmio,pub fail:u32,pub radio_plan:RadioPlan}
/// Only the checkpoint image's first connect brings the entire radio up on
/// the requested channel. All other entry points keep the legacy setup.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum RadioPlan{Legacy,Direct(u16),#[cfg(feature="auto-beacon")] Discover}
impl RadioPlan{
    #[cfg(feature="packet-telemetry")]
    pub fn uses_connected_filter(self)->bool {
        match self {
            Self::Legacy => false,
            Self::Direct(_) => true,
            #[cfg(feature="auto-beacon")]
            Self::Discover => true,
        }
    }
    pub fn for_connect(image:bool,channel:u8)->Self{
        if cfg!(feature="connect-checkpoints")&&image&&(1..=11).contains(&channel){
            Self::Direct(2407+5*u16::from(channel))
        }else{Self::Legacy}
    }
    fn initial_mhz(self)->u16{match self{Self::Legacy=>2412,Self::Direct(freq)=>freq,#[cfg(feature="auto-beacon")] Self::Discover=>2412}}
    pub fn finish(self,channel:u8,mut tune:impl FnMut(u16)->bool)->bool{
        let expected=2407+5*u16::from(channel);
        match self{Self::Legacy=>tune(expected),Self::Direct(actual)=>actual==expected,
            #[cfg(feature="auto-beacon")] Self::Discover=>tune(expected)}
    }
}
const DRAIN_QUALIFIED:bool=false;

/// Read-only DOS preflight; startup still enforces both real DMA gates.
#[unsafe(no_mangle)]
pub extern "C" fn ath_dma_policy() -> u32 {
    if DRAIN_QUALIFIED&&!cfg!(feature="prepare-only") { 0 } else { 6 }
}
impl DmaPlatform for Platform{
    fn lock(&mut self,l:u32,n:u32)->Option<u32>{lock(l,n)}
    fn unlock(&mut self,l:u32,n:u32)->bool{unlock(l,n)}
    fn initialize(&mut self,r:Region)->bool{prepare(self,r,false,self.radio_plan)==0}
    fn enable_master(&mut self)->bool{!cfg!(feature="prepare-only")&&DRAIN_QUALIFIED&&unsafe{ath_cb_master(self.slot,1)}==0}
    fn isolate_before_image_start(&mut self)->bool{
        #[cfg(feature="retained-bench")]
        {
            // Only before the first use of the owned region. Master-off
            // readback is not used as evidence of any completed write.
            self.slot==0&&self.mmio.read(0x4020)==0x78
                &&unsafe{ath_cb_master(self.slot,0)}==0
        }
        #[cfg(not(feature="retained-bench"))]
        { self.isolate() }
    }
    fn enable_image_master(&mut self)->bool{
        #[cfg(feature="retained-bench")]
        {
            if self.slot!=0||self.mmio.read(0x4020)!=0x78{return false;}
            crate::checkpoint::mark(crate::checkpoint::Stage::MasterCall);
            let enabled=unsafe{ath_cb_master(self.slot,1)}==0;
            if enabled{crate::checkpoint::mark(crate::checkpoint::Stage::MasterReturned);}
            enabled
        }
        #[cfg(not(feature="retained-bench"))]
        { self.enable_master() }
    }
    fn stop_engines(&mut self)->bool{
        let masked=engine::mask_irqs(&mut self.mmio);
        let stopped=engine::stop_all(&mut self.mmio).is_ok();
        masked&&stopped
    }
    fn isolate(&mut self)->bool{
        // No claim of a qualified drain from command readback alone.
        let off=unsafe{ath_cb_master(self.slot,0)}==0;
        off&&DRAIN_QUALIFIED&&self.mmio.delay_ms(10)
    }
}
/// The common pre-master prefix of a connection. There is deliberately
/// no method on this interface to enable bus mastering or start an engine.
trait PrepareIo{
    fn master_off(&mut self)->bool;
    fn mask(&mut self)->bool;
    fn stop(&mut self)->bool;
    fn radio(&mut self,freq:u16)->bool;
    fn ring(&mut self,r:Region);
    #[cfg(feature="auto-beacon")] fn beacon_only(&mut self)->bool;
}
fn prepare(io:&mut impl PrepareIo,r:Region,diagnostic:bool,plan:RadioPlan)->u32{
    if diagnostic&&!io.master_off(){return 4;}
    if !io.mask()||!io.stop(){return 5;}
    if !io.radio(plan.initial_mhz()){return 7;}
    if !io.master_off()||!io.mask()||((diagnostic||!matches!(plan,RadioPlan::Legacy))&&!io.stop()){return 8;}
    #[cfg(feature="auto-beacon")]
    if matches!(plan,RadioPlan::Discover)&&!io.beacon_only(){return 8;}
    io.ring(r);
    0
}
impl PrepareIo for Platform{
    fn master_off(&mut self)->bool{(unsafe{ath_cb_master(self.slot,0)})==0}
    fn mask(&mut self)->bool{engine::mask_irqs(&mut self.mmio)}
    fn stop(&mut self)->bool{engine::stop_all(&mut self.mmio).is_ok()}
    fn radio(&mut self,freq:u16)->bool{radio::ar2413_radio_init_11g(&mut self.mmio,freq,&mut self.fail)}
    #[cfg(feature="auto-beacon")] fn beacon_only(&mut self)->bool{radio::ar2413_beacon_only(&mut self.mmio)}
    fn ring(&mut self,r:Region){
        unsafe{core::ptr::write_bytes(r.linear as *mut u8,0,WIFI_DMA_SIZE);}
        initialize_rx(r,|o,v|unsafe{core::ptr::write_volatile((r.linear as usize+o)as *mut u32,v)});
    }
}
#[cfg(feature="prepare-only")]
pub fn prepare_only(io:&mut Platform,r:Region)->u32{
    if io.slot!=0||io.mmio.read(0x4020)!=0x78{return 2;}
    prepare(io,r,true,RadioPlan::Legacy)
}
#[cfg(test)]
mod prepare_tests{
    use super::*;
    struct Mock{calls:std::vec::Vec<u8>,fail_at:usize,frequency:Option<u16>}
    impl Mock{
        fn check(&mut self,step:u8)->bool{self.calls.push(step);self.calls.len()!=self.fail_at}
    }
    impl PrepareIo for Mock{
        fn master_off(&mut self)->bool{self.check(1)}
        fn mask(&mut self)->bool{self.check(2)}
        fn stop(&mut self)->bool{self.check(3)}
        fn radio(&mut self,freq:u16)->bool{self.frequency=Some(freq);self.check(4)}
        fn ring(&mut self,_:Region){assert!(self.check(5));}
        #[cfg(feature="auto-beacon")] fn beacon_only(&mut self)->bool{self.check(6)}
    }
    #[test]
    fn diagnostic_checks_isolation_first_and_checks_engines_after_radio(){
        let r=Region::new(0x20000,0x40000).unwrap();
        let checks=[1,2,3,4,1,2,3,5];
        for (n,status) in [(1,4),(2,5),(3,5),(4,7),(5,8),(6,8),(7,8),(0,0)]{
            let mut mock=Mock{calls:std::vec::Vec::new(),fail_at:n,frequency:None};
            assert_eq!(prepare(&mut mock,r,true,RadioPlan::Legacy),status);
            assert_eq!(mock.calls,checks[..if n==0{8}else{n}]);
        }
    }
    #[test]
    fn connect_preparation_keeps_original_order(){
        let r=Region::new(0x20000,0x40000).unwrap();
        let mut mock=Mock{calls:std::vec::Vec::new(),fail_at:0,frequency:None};
        assert_eq!(prepare(&mut mock,r,false,RadioPlan::Legacy),0);
        assert_eq!(mock.calls,[2,3,4,1,2,5]);
        assert_eq!(mock.frequency,Some(2412));
    }
    #[test]
    fn direct_init_uses_target_then_rechecks_isolation_and_stops_before_ring(){
        let r=Region::new(0x20000,0x40000).unwrap();
        for (fail_at,status,calls) in [(0,0,7),(3,7,3),(4,8,4),(5,8,5),(6,8,6)]{
            let mut m=Mock{calls:std::vec::Vec::new(),fail_at,frequency:None};
            assert_eq!(prepare(&mut m,r,false,RadioPlan::Direct(2437)),status);
            assert_eq!(m.frequency,Some(2437));
            assert_eq!(m.calls,[2,3,4,1,2,3,5][..calls]);
        }
    }
    #[cfg(feature="auto-beacon")]
    #[test]
    fn discovery_verifies_rx_only_before_ring_and_reuses_lightweight_tune(){
        let r=Region::new(0x20000,0x40000).unwrap();
        for (fail,status,seq) in [(0,0,&[2,3,4,1,2,3,6,5][..]),(7,8,&[2,3,4,1,2,3,6][..])]{
            let mut m=Mock{calls:std::vec::Vec::new(),fail_at:fail,frequency:None};
            assert_eq!(prepare(&mut m,r,false,RadioPlan::Discover),status);
            assert_eq!(m.frequency,Some(2412));assert_eq!(m.calls,seq);
        }
        assert!(RadioPlan::Discover.finish(1,|mhz|mhz==2412));
        assert!(!RadioPlan::Discover.finish(1,|_|false));
    }
    #[test]
    fn only_checkpoint_image_selects_direct_and_never_retunes(){
        use RadioPlan::*;
        for (channel,freq) in [(1,2412),(6,2437),(11,2462)]{
            assert_eq!(RadioPlan::for_connect(true,channel),
                if cfg!(feature="connect-checkpoints"){Direct(freq)}else{Legacy});
            assert_eq!(RadioPlan::for_connect(false,channel),Legacy);
            assert!(Direct(freq).finish(channel,|_|panic!("direct path must not retune")));
            assert!(!Direct(freq).finish(0,|_|panic!("mismatch must fail closed")));
            assert!(Legacy.finish(channel,|observed|observed==freq));
        }
        for channel in [0,12,255]{assert_eq!(RadioPlan::for_connect(true,channel),Legacy);}
    }
}

#[cfg(target_arch="x86")]
fn lock(l:u32,n:u32)->Option<u32>{
    let phys:u32;let failed:u32;
    unsafe{core::arch::asm!("push esi","mov esi,eax","int 0x20",".word 1",".word 4","sbb eax,eax","pop esi",inlateout("eax")l=>failed,inlateout("ecx")n=>_,inlateout("edx")0u32=>phys);}
    if failed==0{Some(phys)}else{None}
}
#[cfg(target_arch="x86")]
fn unlock(l:u32,n:u32)->bool{
    let failed:u32;
    unsafe{core::arch::asm!("push esi","mov esi,eax","int 0x20",".word 2",".word 4","sbb eax,eax","pop esi",inlateout("eax")l=>failed,inlateout("ecx")n=>_,inlateout("edx")0u32=>_);}
    failed==0
}
#[cfg(not(target_arch="x86"))]
fn lock(_:u32,_:u32)->Option<u32>{None}
#[cfg(not(target_arch="x86"))]
fn unlock(_:u32,_:u32)->bool{false}

pub struct ScanAdapter<'a>{pub mmio:&'a mut Mmio,pub region:Region}
impl RegisterIo for ScanAdapter<'_>{
    fn read(&mut self,o:usize)->u32{self.mmio.read(o)}
    fn write(&mut self,o:usize,v:u32){self.mmio.write(o,v)}
    fn delay_ms(&mut self,ms:u32)->bool{self.mmio.delay_ms(ms)}
    fn spin_us_hint(&mut self){self.mmio.spin_us_hint()}
}
impl ferric_ath5k::scan::ScanIo for ScanAdapter<'_>{
    fn dma_read(&mut self,o:usize)->u32{
        if o>WIFI_DMA_SIZE-4||o&3!=0{return 0;}
        unsafe{core::ptr::read_volatile((self.region.linear as usize+o)as *const u32)}
    }
    fn dma_write(&mut self,o:usize,v:u32){
        if o<=WIFI_DMA_SIZE-4&&o&3==0{unsafe{core::ptr::write_volatile((self.region.linear as usize+o)as *mut u32,v)}}
    }
    fn copy_frame(&mut self,o:usize,dst:&mut [u8])->bool{
        if o.checked_add(dst.len()).is_none_or(|end|end>WIFI_DMA_SIZE){return false;}
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
        unsafe{core::ptr::copy_nonoverlapping((self.region.linear as usize+o) as *const u8,dst.as_mut_ptr(),dst.len());}
        true
    }
}

impl ferric_ath5k::transport::TransportIo for ScanAdapter<'_>{
    #[cfg(feature="packet-telemetry")]
    fn observe_tx(&mut self,status:ferric_ath5k::connection::AuthTx,raw:Option<u32>){crate::net_diag::tx(status,raw)}
    #[cfg(feature="packet-telemetry")]
    fn observe_rx(&mut self,status:u32){crate::net_diag::rx(status)}
    #[cfg(feature="packet-telemetry")]
    fn observe_rx_poll(&mut self){crate::net_diag::poll()}
    fn copy_tx(&mut self,o:usize,src:&[u8])->bool{
        if o.checked_add(src.len()).is_none_or(|e|e>WIFI_DMA_SIZE){return false;}
        unsafe{core::ptr::copy_nonoverlapping(src.as_ptr(),(self.region.linear as usize+o) as *mut u8,src.len());}
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
        true
    }
}

#[cfg(all(test, feature = "packet-telemetry", feature = "auto-beacon"))]
#[test]
fn combined_bench_filters_both_connection_paths_but_not_legacy() {
    assert!(RadioPlan::Discover.uses_connected_filter());
    assert!(RadioPlan::Direct(2412).uses_connected_filter());
    assert!(!RadioPlan::Legacy.uses_connected_filter());
}
