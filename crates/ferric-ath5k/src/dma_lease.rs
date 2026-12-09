//! Explicit DMA lifetime for the standalone backend. A failed operation
//! never discards a lock or assumes a failed enable left mastering disabled.
use crate::dma::{Region,WIFI_DMA_SIZE};

pub trait DmaPlatform {
    /// Return a locked, contiguous physical range or None (no lock retained).
    fn lock(&mut self,linear:u32,len:u32)->Option<u32>;
    /// Release the exact lock, reporting failure without losing ownership.
    fn unlock(&mut self,linear:u32,len:u32)->bool;
    /// Prepare descriptor memory while mastering is disabled.
    fn initialize(&mut self,region:Region)->bool;
    /// Enable child PCI mastering, with readback.
    fn enable_master(&mut self)->bool;
    /// Pre-start, image-lifetime-only admission. Never used for release.
    fn isolate_before_image_start(&mut self)->bool{self.isolate()}
    /// Start against the already reserved image, not a DOS-supplied block.
    fn enable_image_master(&mut self)->bool{self.enable_master()}
    /// Mask interrupts and stop all engines, with bounded polling.
    fn stop_engines(&mut self)->bool;
    /// Disable child mastering, verify and drain outstanding DMA.
    fn isolate(&mut self)->bool;
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Error{Busy,Invalid,Lock,Initialize,Enable,Cleanup}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum State{Empty,Locked,PossiblyActive,Isolated}
pub struct Lease{state:State,linear:u32,region:Option<Region>,image_owned:bool}
impl Default for Lease{fn default()->Self{Self::new()}}
impl Lease{
    pub const fn new()->Self{Self{state:State::Empty,linear:0,region:None,image_owned:false}}
    pub fn state(&self)->State{self.state}
    pub fn region(&self)->Option<Region>{self.region}
    pub fn can_unload(&self)->bool{self.state==State::Empty&&!self.image_owned}
    pub fn image_owned(&self)->bool{self.image_owned}

    /// The pinned resident supplies the actual mapped region from its
    /// own image, never from DOS. The arena is not released in this boot.
    pub fn start_image(&mut self,io:&mut impl DmaPlatform,r:Region)->Result<Region,Error>{
        if !self.can_unload(){return Err(Error::Busy);}
        const PAGE:u32=4096;
        if r.linear<0xf840_0000||r.linear&(PAGE-1)!=0||r.physical&(PAGE-1)!=0
            ||r.linear.checked_add(WIFI_DMA_SIZE as u32).is_none_or(|end|end>0xff80_0000)
            ||Region::new(r.linear,r.physical)!=Some(r){
            return Err(Error::Invalid);
        }
        // The retained-only pre-start check is never used as release proof.
        if !io.isolate_before_image_start(){return Err(Error::Cleanup);}
        self.image_owned=true;
        self.linear=r.linear;
        self.state=State::Locked;
        self.activate(io,r)
    }
    pub fn start(&mut self,io:&mut impl DmaPlatform,linear:u32)->Result<Region,Error>{
        if !self.can_unload(){return Err(Error::Busy);}
        if linear==0||linear&15!=0||linear.checked_add(WIFI_DMA_SIZE as u32).is_none_or(|end|end>0x100000){return Err(Error::Invalid);}
        // No engine can be active before descriptor initialization.
        if !io.isolate(){return Err(Error::Cleanup);}
        let physical=io.lock(linear,WIFI_DMA_SIZE as u32).ok_or(Error::Lock)?;
        self.linear=linear;self.state=State::Locked;
        let Some(region)=Region::new(linear,physical)else{
            return if self.shutdown(io).is_ok(){Err(Error::Invalid)}else{Err(Error::Cleanup)};
        };
        self.activate(io,region)
    }
    fn activate(&mut self,io:&mut impl DmaPlatform,region:Region)->Result<Region,Error>{
        self.region=Some(region);
        // Initialization may reset PCI configuration or partially start an engine.
        // Treat failure as potentially active until stop and isolation are verified.
        self.state=State::PossiblyActive;
        if !io.initialize(region){
            return if self.shutdown(io).is_ok(){Err(Error::Initialize)}else{Err(Error::Cleanup)};
        }
        // Even failure may have enabled the PCI command bit.
        self.state=State::PossiblyActive;
        let enabled=if self.image_owned{io.enable_image_master()}else{io.enable_master()};
        if !enabled{
            return if self.shutdown(io).is_ok(){Err(Error::Enable)}else{Err(Error::Cleanup)};
        }
        Ok(region)
    }
    pub fn shutdown(&mut self,io:&mut impl DmaPlatform)->Result<(),Error>{
        if self.state==State::Empty{return Ok(());}
        if self.state==State::PossiblyActive{
            let stopped=io.stop_engines();
            let isolated=io.isolate();
            if !stopped||!isolated{return Err(Error::Cleanup);}
            self.state=State::Isolated;
        }
        // Even a qualified stop cannot give image pages back to DOS under
        // this lifetime policy. The JLM and bridge remain resident.
        if self.image_owned{return Err(Error::Cleanup);}
        if !io.unlock(self.linear,WIFI_DMA_SIZE as u32){return Err(Error::Cleanup);}
        self.state=State::Empty;self.linear=0;self.region=None;
        Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    struct Mock{lock:bool,master:bool,fail_enable:bool,fail_stop:bool,fail_isolate:bool,fail_unlock:bool,initialized:bool,fail_initialize:bool,fail_drain:bool,unlock_calls:u8,lock_calls:u8,image:bool,bench_only:bool}
    impl DmaPlatform for Mock{
        fn lock(&mut self,_:u32,_:u32)->Option<u32>{assert!(!self.master);self.lock_calls+=1;self.lock=true;Some(0x40000)}
        fn unlock(&mut self,_:u32,_:u32)->bool{self.unlock_calls+=1;assert!(!self.master);if self.fail_unlock{return false;}self.lock=false;true}
        fn initialize(&mut self,_:Region)->bool{assert!((self.lock||self.image)&&!self.master);self.initialized=true;!self.fail_initialize}
        fn enable_master(&mut self)->bool{assert!(self.initialized&&(self.lock||self.image));self.master=true;!self.fail_enable}
        fn isolate_before_image_start(&mut self)->bool{
            if self.bench_only{!self.master&&!self.fail_isolate}else{self.isolate()}
        }
        fn stop_engines(&mut self)->bool{!self.fail_stop}
        fn isolate(&mut self)->bool{if self.fail_isolate{return false;}self.master=false;!self.fail_drain}
    }
    fn mock()->Mock{Mock{lock:false,master:false,fail_enable:false,fail_stop:false,fail_isolate:false,fail_unlock:false,initialized:false,fail_initialize:false,fail_drain:false,unlock_calls:0,lock_calls:0,image:false,bench_only:false}}
    #[test]fn normal_and_duplicate_start(){let mut m=mock();let mut l=Lease::new();assert!(l.start(&mut m,0x20000).is_ok());assert_eq!(l.start(&mut m,0x30000),Err(Error::Busy));assert!(!l.can_unload());l.shutdown(&mut m).unwrap();assert!(l.can_unload()&&!m.lock);}
    #[test]fn failed_stop_and_isolation_keep_lock(){let mut m=mock();let mut l=Lease::new();l.start(&mut m,0x20000).unwrap();m.fail_stop=true;assert_eq!(l.shutdown(&mut m),Err(Error::Cleanup));assert!(m.lock&&!l.can_unload());m.fail_stop=false;m.fail_isolate=true;assert!(l.shutdown(&mut m).is_err());assert!(m.lock);m.fail_isolate=false;l.shutdown(&mut m).unwrap();}
    #[test]fn uncertain_enable_and_unlock_retry(){let mut m=mock();m.fail_enable=true;m.fail_unlock=true;let mut l=Lease::new();assert_eq!(l.start(&mut m,0x20000),Err(Error::Cleanup));assert_eq!(l.state(),State::Isolated);assert!(m.lock&&!m.master);m.fail_unlock=false;l.shutdown(&mut m).unwrap();assert!(l.can_unload());}
    #[test]fn uncertain_initialization_retains_lock(){
        let mut m=mock();let mut l=Lease::new();
        m.fail_initialize=true;m.fail_stop=true;
        assert_eq!(l.start(&mut m,0x20000),Err(Error::Cleanup));
        assert!(m.lock&&!l.can_unload());m.fail_stop=false;
        l.shutdown(&mut m).unwrap();assert!(!m.lock);
    }
    #[test]fn unproven_drain_blocks_start_before_lock(){
        let mut m=mock();let mut l=Lease::new();m.fail_drain=true;
        assert_eq!(l.start(&mut m,0x20000),Err(Error::Cleanup));
        assert!(l.can_unload()&&!m.lock&&!m.initialized);
        assert_eq!(m.unlock_calls,0);
    }
    #[test]fn master_off_without_drain_retains_the_same_lock(){
        let mut m=mock();let mut l=Lease::new();
        let region=l.start(&mut m,0x20000).unwrap();
        m.fail_drain=true;
        assert_eq!(l.shutdown(&mut m),Err(Error::Cleanup));
        assert!(!m.master&&m.lock&&!l.can_unload());
        assert_eq!(l.state(),State::PossiblyActive);
        assert_eq!(l.region().map(|r|(r.linear,r.physical)),Some((region.linear,region.physical)));
        assert_eq!(m.unlock_calls,0);
        assert_eq!(l.start(&mut m,0x30000),Err(Error::Busy));
        m.fail_drain=false;
        l.shutdown(&mut m).unwrap();
        assert!(l.can_unload()&&!m.lock);
        assert_eq!(m.unlock_calls,1);
    }
    const IMAGE:Region=Region{linear:0xf841_0000,physical:0x400000};

    #[test]
    fn image_never_calls_dos_lock_or_unlock_even_after_verified_stop(){
        let mut m=mock();m.image=true;
        let mut l=Lease::new();
        assert_eq!(l.start_image(&mut m,IMAGE),Ok(IMAGE));
        assert!(l.image_owned()&&!l.can_unload());
        assert_eq!(l.shutdown(&mut m),Err(Error::Cleanup));
        assert_eq!(l.state(),State::Isolated);
        assert!(!m.master);
        assert_eq!(l.region(),Some(IMAGE));
        assert_eq!(l.start(&mut m,0x20000),Err(Error::Busy));
        assert_eq!(l.start_image(&mut m,IMAGE),Err(Error::Busy));
        assert_eq!((m.lock_calls,m.unlock_calls),(0,0));
    }

    #[test]
    fn image_refuses_low_unaligned_or_unproven_memory_before_consuming_lease(){
        let mut m=mock();m.image=true;
        for r in [Region{linear:0x20000,..IMAGE},Region{physical:0x405010,..IMAGE},
            Region{linear:0xff7f_f000,..IMAGE},Region{physical:0,..IMAGE}]{
            let mut l=Lease::new();
            assert_eq!(l.start_image(&mut m,r),Err(Error::Invalid));
            assert!(l.can_unload()&&!l.image_owned());
        }
        m.fail_drain=true;
        let mut l=Lease::new();
        assert_eq!(l.start_image(&mut m,IMAGE),Err(Error::Cleanup));
        assert!(l.can_unload()&&!l.image_owned()&&!m.initialized);
        assert_eq!((m.lock_calls,m.unlock_calls),(0,0));
    }

    #[test]
    fn failed_image_initialization_preserves_the_owner(){
        let mut m=mock();m.image=true;m.fail_initialize=true;m.fail_stop=true;
        let mut l=Lease::new();
        assert_eq!(l.start_image(&mut m,IMAGE),Err(Error::Cleanup));
        assert_eq!(l.region(),Some(IMAGE));
        assert!(l.image_owned()&&!l.can_unload());
        assert_eq!((m.lock_calls,m.unlock_calls),(0,0));
    }
    #[test]
    fn retained_only_start_does_not_qualify_release_or_dos_start(){
        let mut m=mock();m.image=true;m.bench_only=true;m.fail_drain=true;
        let mut l=Lease::new();
        assert_eq!(l.start(&mut m,0x20000),Err(Error::Cleanup));
        assert_eq!(l.start_image(&mut m,IMAGE),Ok(IMAGE));
        assert_eq!(l.shutdown(&mut m),Err(Error::Cleanup));
        assert_eq!(l.region(),Some(IMAGE));
        assert!(l.image_owned()&&!l.can_unload());
        assert_eq!((m.lock_calls,m.unlock_calls),(0,0));
    }
    #[test]fn invalid_dos_range(){let mut m=mock();let mut l=Lease::new();assert_eq!(l.start(&mut m,0xff000),Err(Error::Invalid));assert!(!m.lock);}
}
