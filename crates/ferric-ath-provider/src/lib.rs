//! Experimental standalone AR2413 resident consumer. Probe only: no DMA,
//! association or packet interface until the activation and drain gates pass.
#![cfg_attr(not(test),no_std)]
#![deny(warnings)]
use core::cell::UnsafeCell;
use ferric_cardbus::CardBusSlotInfo;
use ferric_ath5k::dma_lease::Lease;
use ferric_ath5k::scan::WifiScanResult;
use ferric_ath5k::probe::{WifiProbeInfo,read_revision,probe_mapped};
use ferric_ath5k::registers::RegisterIo;
mod registers;
mod arena;
mod dma_platform;
mod checkpoint;
#[cfg(all(feature="retained-bench",feature="prepare-only"))]
compile_error!("prepare-only and retained-bench are mutually exclusive");
mod session;
#[cfg(feature="foreground-recovery-review")]
pub mod recovery;
#[cfg(feature="foreground-recovery-review")]
mod liveness;
#[cfg(feature="foreground-auto-review")]
mod return_gate;
#[cfg(feature="foreground-auto-review")]
mod cross_scan;
mod nonce;
mod packet_api;
#[cfg(feature="packet-telemetry")]
mod net_diag;
mod dos;
mod trace;
mod positive_control;
mod map_localize;
#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo)->!{loop{}}
#[cfg(not(test))]
unsafe extern "C"{
    fn ath_cb_query(slot:u32,dst:*mut CardBusSlotInfo)->u32;
    fn ath_cb_acquire(slot:u32)->u32;
    fn ath_cb_release(slot:u32)->u32;
    fn ath_cb_master(slot:u32,enable:u32)->u32;
    fn ath_map(physical:u32,pages:u32)->u32;
    fn ath_unmap(linear:u32)->u32;
    fn ath_ohci_cfg(offset:u32)->u32;
}
#[cfg(test)]
unsafe fn ath_cb_query(_:u32,_:*mut CardBusSlotInfo)->u32{0}
#[cfg(test)]
unsafe fn ath_cb_acquire(_:u32)->u32{5}
#[cfg(test)]
unsafe fn ath_cb_release(_:u32)->u32{4}
#[cfg(test)]
unsafe fn ath_cb_master(_:u32,_:u32)->u32{5}
#[cfg(test)]
unsafe fn ath_map(_:u32,_:u32)->u32{0}
#[cfg(test)]
unsafe fn ath_unmap(_:u32)->u32{0}
#[cfg(test)]
unsafe fn ath_ohci_cfg(_:u32)->u32{u32::MAX}
struct Resident{slot:Option<u32>,linear:u32,diag_linear:u32,control_linear:u32,map_trace:trace::MapTrace,dma:Lease,info:WifiProbeInfo,trace:trace::Trace,scan:WifiScanResult,link:Option<session::Link>,pause:session::Pause,nonce:nonce::Guard,nf_ticks:u32,
    #[cfg(feature="foreground-recovery-review")] recovery_spent:bool,
}
struct Cell(UnsafeCell<Resident>);
unsafe impl Sync for Cell{}
static STATE:Cell=Cell(UnsafeCell::new(Resident{slot:None,linear:0,diag_linear:0,control_linear:0,map_trace:trace::MapTrace::ZERO,dma:Lease::new(),info:WifiProbeInfo::ZERO,trace:trace::Trace::ZERO,scan:WifiScanResult::ZERO,link:None,pause:session::Pause::None,nonce:nonce::Guard::new(),nf_ticks:0,
    #[cfg(feature="foreground-recovery-review")] recovery_spent:false,
}));
fn state()->&'static mut Resident{unsafe{&mut *STATE.0.get()}}
fn eligible(info:&CardBusSlotInfo)->bool{
    info.present!=0&&info.stage==5&&info.card_present!=0&&info.is_cardbus!=0&&info.powered_3v3!=0&&
    info.card_vid==0x168c&&info.card_did==0x001a&&info.card_bar0!=0&&info.card_bar0&0xffff==0
}
#[unsafe(no_mangle)]
pub extern "C" fn ath_version()->u32{0x10000}
/// Status 0=MAC/EEPROM probe completed, 1=invalid, 2=busy, 5=no ready child,
/// 6=mapping failed, 7=cleanup retained, 8=partial MAC/EEPROM probe. No DMA.
#[unsafe(no_mangle)]
pub extern "C" fn ath_probe(slot:u32)->u32{
    if slot>=2{return 1;}
    let s=state();if s.slot.is_some()||s.control_linear!=0{return 2;}
    s.info=WifiProbeInfo::ZERO;s.trace=trace::Trace::ZERO;s.map_trace=trace::MapTrace::ZERO;
    let mut info=CardBusSlotInfo::ZERO;
    if unsafe{ath_cb_query(slot,&mut info)}!=1||!eligible(&info){return 5;}
    if unsafe{ath_cb_acquire(slot)}!=0{return 5;}
    s.slot=Some(slot);
    if unsafe{ath_cb_master(slot,0)}!=0{return 7;}
    s.linear=unsafe{ath_map(info.card_bar0,16)};
    if s.linear==0 {
        return if ath_shutdown()==0{6}else{7};
    }
    let mut p=WifiProbeInfo::ZERO;
    p.present=1;p.stage=2;p.slot=slot as u8;p.pci_vid=info.card_vid;p.pci_did=info.card_did;
    p.bar0_phys=info.card_bar0;p.bar0_lin=s.linear;
    let mut mmio=trace::Observed{inner:registers::Mmio(s.linear),trace:&mut s.trace};
    let rev=read_revision(&mut mmio);
    // Sample the three read-only observations even when SREV is invalid.
    // These registers are already inside the claimed 64 KiB BAR. Preserve
    // the last traced operation and counts for the actual probe sequence.
    mmio.trace.sleep_initial=mmio.inner.read(0x4004);
    mmio.trace.pcicfg_initial=mmio.inner.read(0x4010);
    mmio.trace.reset_initial=mmio.inner.read(0x4000);
    // Compare the exact SREV page through an independent one-page mapping.
    // Only on invalid SREV; no hardware writes, no alias mapping during reset.
    if rev==0||rev==u32::MAX {
        s.map_trace.full_srev=rev;
        s.map_trace.status=1;
        if let Some(physical)=info.card_bar0.checked_add(0x4000){
            s.diag_linear=unsafe{ath_map(physical,1)};
            if s.diag_linear!=0{
                s.map_trace.status=2;
                s.map_trace.single_srev=registers::Mmio(s.diag_linear).read(0x20);
                if unsafe{ath_unmap(s.diag_linear)}==0{
                    s.map_trace.status=3;
                    s.info=p;
                    return 7;
                }
                s.diag_linear=0;
            }
        }
    }
    probe_mapped(&mut mmio,&mut p,rev);
    // PCI reset can alter configuration; recheck mastering even on failure.
    s.info=p;
    if unsafe{ath_cb_master(slot,0)}!=0{return 7;}
    if p.stage==4{0}else{8}
}
/// Experimental DMA start. Fails closed before locking any DOS memory
/// until the PCI drain gate is qualified.
#[unsafe(no_mangle)]
pub extern "C" fn ath_dma_start(seg:u32)->u32{
    let s=state();
    let Some(slot)=s.slot else{return 5;};
    if s.link.is_some()||!s.dma.can_unload(){return 2;}
    if s.linear==0||s.info.stage!=4||s.info.mac_ok==0||!dos::valid_dma_segment(seg){return 1;}
    let mut io=dma_platform::Platform{slot,mmio:registers::Mmio(s.linear),fail:0,radio_plan:dma_platform::RadioPlan::Legacy};
    match s.dma.start(&mut io,seg<<4){Ok(_)=>0,Err(_)=>if s.dma.can_unload(){9}else{7}}
}
// Non-address DOS request tag; outside every admissible DOS segment.
const IMAGE_ARENA_TAG:u32=0xffff;
const RETAINED_BENCH:bool=cfg!(feature="retained-bench");
fn verified_bench_endpoint(s:&Resident)->bool{
    s.slot==Some(0)&&s.linear!=0&&s.info.stage==4&&s.info.mac_ok!=0&&
        s.info.srev==0x78&&s.info.pci_vid==0x168c&&s.info.pci_did==0x001a
}

/// Fixed diagnostic entry. No request/credential, packet hook, engine start or DMA lease.
#[unsafe(no_mangle)]
pub extern "C" fn ath_prepare_only()->u32{
    #[cfg(not(feature="prepare-only"))]
    { 6 }
    #[cfg(feature="prepare-only")]
    {
        let s=state();
        if !verified_bench_endpoint(s)||!s.dma.can_unload()||s.link.is_some()
            ||!matches!(s.pause,session::Pause::None){return 2;}
        let Some(region)=arena::owned_region()else{return 3;};
        let mut io=dma_platform::Platform{slot:0,mmio:registers::Mmio(s.linear),fail:0,radio_plan:dma_platform::RadioPlan::Legacy};
        dma_platform::prepare_only(&mut io,region)
    }
}

fn ath_dma_start_image(radio_plan:dma_platform::RadioPlan, detail:&mut u32)->u32{
    if !RETAINED_BENCH{return 6;}
    let s=state();
    let Some(slot)=s.slot else{return 5;};
    if s.link.is_some()||!s.dma.can_unload(){return 2;}
    if !verified_bench_endpoint(s){return 5;}
    let Some(region)=arena::owned_region()else{return 5;};
    let mut io=dma_platform::Platform{slot,mmio:registers::Mmio(s.linear),fail:0,radio_plan};
    let result=s.dma.start_image(&mut io,region);
    *detail=io.fail;
    match result{Ok(_)=>0,Err(_)=>if s.dma.can_unload(){9}else{7}}
}

/// Check before ATHSTOP or DLL detach can remove hooks or CardBus state.
#[unsafe(no_mangle)]
pub extern "C" fn ath_image_retained()->u32{
    u32::from(state().dma.image_owned())
}
/// Internal scan transaction. No DOS DMA service until the allocation
/// lifetime and drain gate are qualified.
#[unsafe(no_mangle)]
pub extern "C" fn ath_scan(seg:u32)->u32{
    let status=ath_dma_start(seg);
    if status!=0{return status;}
    let s=state();
    let (Some(slot),Some(region))=(s.slot,s.dma.region())else{return 7;};
    let mut io=dma_platform::Platform{slot,mmio:registers::Mmio(s.linear),fail:0,radio_plan:dma_platform::RadioPlan::Legacy};
    let result={
        let mut scan_io=dma_platform::ScanAdapter{mmio:&mut io.mmio,region};
        ferric_ath5k::scan::passive_scan(&mut scan_io,region,&mut s.scan)
    };
    if s.dma.shutdown(&mut io).is_err(){return 7;}
    if result.is_ok(){0}else{8}
}
#[derive(Clone, Copy)]
enum RetainReason { Unknown, Start(u32), SessionCleanup(session::SessionFailure, ferric_ath5k::connection::AuthTrace), State,
    #[cfg(feature="auto-beacon")] NoAp,
    #[cfg(feature="auto-beacon")] ScanIo,
}

/// Internal connection path. Explicit AP selection and externally supplied
/// fresh SNonce. Preserve the existing raw entry's status ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_connect_internal(seg:u32,req:*mut ferric_ath5k::connection::WifiConnectReq,nonce:*const [u8;32])->u32{
    if req.is_null()||nonce.is_null(){return 1;}
    let r=unsafe{core::ptr::read_unaligned(req)};
    let sn=unsafe{core::ptr::read_unaligned(nonce)};
    connect_internal(seg,&r,&sn,&mut RetainReason::Unknown)
}
fn connect_internal(seg:u32,r:&ferric_ath5k::connection::WifiConnectReq,sn:&[u8;32],reason:&mut RetainReason)->u32{
    if !session::valid(r,sn){return 1;}
    if state().info.aes_hw==0{return 5;}
    if seg==IMAGE_ARENA_TAG {
        if !RETAINED_BENCH{return 6;}
    }else if !dos::valid_dma_segment(seg){return 1;}
    let s=state();
    let Some(sn)=s.nonce.issue(sn,&s.info.mac,&r.bssid)else{return 1;};
    let radio_plan=dma_platform::RadioPlan::for_connect(seg==IMAGE_ARENA_TAG,r.channel);
    let mut detail=0;
    let status=if seg==IMAGE_ARENA_TAG{ath_dma_start_image(radio_plan,&mut detail)}else{ath_dma_start(seg)};
    if status!=0{
        if status==7{*reason=RetainReason::Start(detail);}
        return status;
    }
    complete_session(r,sn,reason,radio_plan)
}

#[cfg(feature="auto-beacon")]
fn connect_auto(r:&mut ferric_ath5k::connection::WifiConnectReq,seed:&[u8;32],reason:&mut RetainReason)->u32{
    if !(1..=32).contains(&r.ssid_len)||!(8..=63).contains(&r.pass_len)
        ||seed.iter().all(|b|*b==seed[0]){return 1;}
    let s=state();
    if s.info.aes_hw==0{return 5;}
    if !matches!(s.pause,session::Pause::None){return 2;}
    let plan=dma_platform::RadioPlan::Discover;
    let mut detail=0;
    let status=ath_dma_start_image(plan,&mut detail);
    if status!=0{
        if status==7{*reason=RetainReason::Start(detail);}
        return status;
    }
    let s=state();
    let (Some(slot),Some(region))=(s.slot,s.dma.region())else{
        *reason=RetainReason::State;
        return 7;
    };
    let mut io=dma_platform::Platform{slot,mmio:registers::Mmio(s.linear),fail:0,radio_plan:plan};
    let target=ferric_ath5k::scan::find_wpa2_target(
        &mut dma_platform::ScanAdapter{mmio:&mut io.mmio,region},region,&r.ssid[..r.ssid_len as usize]);
    match target{
        Ok(Some(t))=>{
            r.bssid=t.bssid;r.channel=t.channel;
            if let Some(sn)=s.nonce.issue(seed,&s.info.mac,&r.bssid){
                return complete_session(r,sn,reason,plan);
            }
            *reason=RetainReason::State;
        }
        Ok(None)=>*reason=RetainReason::NoAp,
        Err(_)=>*reason=RetainReason::ScanIo,
    }
    checkpoint::mark(checkpoint::Stage::Cleanup);
    let _=s.dma.shutdown(&mut io);
    7 // Never claim releasable cleanup or retry for an image-owned arena.
}

fn complete_session(r:&ferric_ath5k::connection::WifiConnectReq,sn:[u8;32],reason:&mut RetainReason,
                    radio_plan:dma_platform::RadioPlan)->u32{
    let s=state();
    let (Some(slot),Some(region))=(s.slot,s.dma.region())else{
        *reason=RetainReason::State;
        return 7;
    };
    let mut io=dma_platform::Platform{slot,mmio:registers::Mmio(s.linear),fail:0,radio_plan:dma_platform::RadioPlan::Legacy};
    let mut trace=ferric_ath5k::connection::AuthTrace::default();
    let result={
        let mut adapter=dma_platform::ScanAdapter{mmio:&mut io.mmio,region};
        session::establish(&mut adapter,region,s.info.mac,r,sn,&mut trace,radio_plan)
    };
    checkpoint::mark(checkpoint::Stage::SessionReturned);
    match result{
        Ok(link)=>{
            #[cfg(feature="foreground-recovery-review")]
            let link = link.with_generation(s.nonce.generation());
            s.link=Some(link);0
        }
        Err(failure)=>{
            checkpoint::mark(checkpoint::Stage::Cleanup);
            if s.dma.shutdown(&mut io).is_err(){*reason=RetainReason::SessionCleanup(failure,trace);7}else{8}
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn ath_connect_policy()->u32{
    let s=state();
    if !RETAINED_BENCH{return dma_platform::ath_dma_policy();}
    if !verified_bench_endpoint(s){return 6;}
    match s.pause{
        session::Pause::None if s.dma.can_unload()&&s.link.is_none()=>8,
        session::Pause::Parked(_) if s.dma.image_owned()
            &&s.link.is_none()&&s.pause.status(s.dma.region())==0=>4,
        _=>5,
    }
}

/// Read-only local state: no MMIO, transport, credentials, or address data.
#[unsafe(no_mangle)]
pub extern "C" fn ath_connection_state()->u32{
    let s=state();
    let flags=if RETAINED_BENCH&&verified_bench_endpoint(s){0}else{dma_platform::ath_dma_policy()};
    let phase=if s.link.is_some(){2}
        else if matches!(s.pause,session::Pause::Parked(_)){
            if s.pause.status(s.dma.region())==0{3}else{4}
        }
        else if matches!(s.pause,session::Pause::Fault)||!s.dma.can_unload(){4}
        else if s.info.stage==4&&s.linear!=0&&s.slot.is_some(){1}
        else{0};
    // Bit 8 records the global DMA gate; phase 3 alone is not permission.
    phase|((u32::from(flags!=0))<<8)
}

fn ath_reconnect(r:&ferric_ath5k::connection::WifiConnectReq,sn:[u8;32],detail:&mut Option<session::RejoinDetail>)->u32{
    ath_reconnect_to(r,sn,detail,None,false)
}
fn ath_reconnect_to(r:&ferric_ath5k::connection::WifiConnectReq,sn:[u8;32],detail:&mut Option<session::RejoinDetail>,replacement:Option<[u8;6]>,sweep:bool)->u32{
    use session::RejoinDetail as D;
    *detail=None;
    if packet_api::ath_packet_callback_active()!=0{return 2;}
    if ath_connect_policy()!=4||!session::valid(r,&sn){return 5;}
    let s=state();
    let Some(region)=s.dma.region()else{*detail=Some(D::RetainedState);return 7;};
    let session::Pause::Parked(ref point)=s.pause else{*detail=Some(D::RetainedState);return 7;};
    if !point.matches(region,r)||s.slot.is_none()||s.linear==0{return 5;}
    if s.dma.image_owned()&&arena::owned_region()!=Some(region){
        s.pause=session::Pause::Fault;*detail=Some(D::RetainedState);return 7;
    }
    if sweep&&!cfg!(feature="foreground-auto-review"){return 5;}
    let target=(replacement.unwrap_or(r.bssid),r.channel);
    if target.0==[0;6]||target.0[0]&1!=0{return 5;}
    let nonce=if sweep{None}else{
        let Some(nonce)=s.nonce.issue(&sn,&s.info.mac,&target.0)else{return 1;};
        Some(nonce)
    };
    let session::Pause::Parked(point)=core::mem::replace(&mut s.pause,session::Pause::Fault)
        else{*detail=Some(D::RetainedState);return 7;};
    let mut mmio=registers::Mmio(s.linear);
    ferric_ath5k::engine::set_irq_rx(&mut mmio,false);
    let mut io=dma_platform::ScanAdapter{mmio:&mut mmio,region};
    #[cfg(feature="foreground-auto-review")]
    let (target,point,nonce)=if sweep{
        use crate::cross_scan::Failure;
        let mut point=point;
        let target=match crate::cross_scan::find(&mut io,region,s.info.mac,point.bssid,
            &mut point.rx_index,&r.ssid[..usize::from(r.ssid_len)],s.info.srev){
            Ok(v)=>v,
            Err(Failure::NoCandidate(counts))=>return 0xac00_0007|(u32::from(counts)<<8),
            Err(Failure::UnsafeState)=>{*detail=Some(D::ScanUnsafe);return 7;},
        };
        let nonce=s.nonce.issue(&sn,&s.info.mac,&target.0);
        (target,point,nonce)
    }else{(target,point,nonce)};
    let Some(sn)=nonce else{*detail=Some(D::InvalidInput);return 7;};
    match session::resume(&mut io,point,s.info.mac,r,sn,s.info.srev,target,sweep){
        Ok(link)=>{
            #[cfg(feature="foreground-recovery-review")]
            let link = link.with_generation(s.nonce.generation());
            s.link=Some(link);s.pause=session::Pause::None;
            if packet_api::ath_packet_ready()!=0 { ath_irq_enable(1); }
            0
        }
        // No release/reinitialization on a failed attempt. The old packet
        // handles stay offline and full teardown retains its original gates.
        Err(reason)=>{*detail=Some(reason);7},
    }
}
/// Internal Ethernet data path, still unreachable from DOS.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_send_internal(src:*const u8,len:u32)->u32{
    if src.is_null()||!(14..=1514).contains(&len){return 1;}
    let s=state();let (Some(link),Some(region))=(s.link.as_mut(),s.dma.region())else{return 5;};
    let mut mmio=registers::Mmio(s.linear);
    let mut io=dma_platform::ScanAdapter{mmio:&mut mmio,region};
    if link.send(&mut io,region,unsafe{core::slice::from_raw_parts(src,len as usize)}){0}else{8}
}
#[unsafe(no_mangle)]
pub extern "C" fn ath_irq_ack()->u32{
    let s=state();
    if s.linear==0||s.link.is_none(){return 0;}
    let mut mmio=registers::Mmio(s.linear);
    ferric_ath5k::engine::ack_irq(&mut mmio)
}
#[unsafe(no_mangle)]
pub extern "C" fn ath_irq_enable(enable:u32){
    let s=state();
    if s.linear==0{return;}
    let mut mmio=registers::Mmio(s.linear);
    ferric_ath5k::engine::set_irq_rx(&mut mmio,enable!=0);
    #[cfg(target_arch="x86")]
    if enable!=0 {
        // Unmask IRQ 11 on slave PIC (0xA1 bit 3) and cascade IRQ 2 on master PIC (0x21 bit 2).
        unsafe {
            let mut m: u8;
            core::arch::asm!("in al, 0xa1", out("al") m, options(nomem, nostack));
            core::arch::asm!("out 0xa1, al", in("al") m & !0x08, options(nomem, nostack));
            core::arch::asm!("in al, 0x21", out("al") m, options(nomem, nostack));
            core::arch::asm!("out 0x21, al", in("al") m & !0x04, options(nomem, nostack));
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn ath_timer_tick(){
    let s=state();
    if s.linear==0||s.link.is_none(){return;}
    #[cfg(feature="foreground-recovery-review")]
    if let Some(link) = s.link.as_mut() {
        link.liveness.tick();
        #[cfg(feature="foreground-auto-review")]
        link.return_gate.tick(link.liveness.pending());
    }
    s.nf_ticks=s.nf_ticks.wrapping_add(1);
    if s.nf_ticks>=182 {
        s.nf_ticks=0;
        let mut mmio=registers::Mmio(s.linear);
        ferric_ath5k::radio::trigger_nf_cal(&mut mmio);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_receive_internal(dst:*mut u8,capacity:u32)->u32{
    if dst.is_null()||capacity<1514||capacity>1600{return 0;}
    let s=state();let (Some(link),Some(region))=(s.link.as_mut(),s.dma.region())else{return 0;};
    let mut mmio=registers::Mmio(s.linear);
    let mut io=dma_platform::ScanAdapter{mmio:&mut mmio,region};
    match link.receive(&mut io,region,unsafe{core::slice::from_raw_parts_mut(dst,capacity as usize)}){
        Ok(Some(n))=>n as u32,Ok(None)=>0,Err(_)=>{s.link=None;0}
    }
}
/// Ring-0 caller provides a writable 44-byte ABI buffer. DOS wrapper bounds it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_query(dst:*mut WifiProbeInfo)->u32{
    if dst.is_null(){return 1;}
    let mut p=state().info;
    p.bar0_lin=0; // do not expose privileged linear address to DOS
    unsafe{core::ptr::write_unaligned(dst,p)};
    0
}
/// Separate versioned diagnostic record, preserving the 44-byte probe ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_trace(dst:*mut trace::Trace)->u32{
    if dst.is_null(){return 1;}
    unsafe{core::ptr::write_unaligned(dst,state().trace)};0
}
/// Separate 16-byte mapping comparison record; no linear addresses exposed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_map_trace(dst:*mut trace::MapTrace)->u32{
    if dst.is_null(){return 1;}
    unsafe{core::ptr::write_unaligned(dst,state().map_trace)};0
}
/// Fixed-board positive control, independent of CardBus activation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_positive_control(dst:*mut u32)->u32{
    if dst.is_null(){return 1;}
    let s=state();
    let mut io=positive_control::Platform;
    let result=positive_control::run(&mut io,&mut s.control_linear,s.slot.is_some());
    for (i,value) in result.into_iter().enumerate(){
        unsafe{core::ptr::write_unaligned(dst.add(i),value);}
    }
    0
}
/// Fixed read-only localization while CardBus owns the socket. Dispatch is
/// serialized with interrupts disabled; no consumer or DMA may be active.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_localize(dst:*mut u32)->u32{
    if dst.is_null(){return 1;}
    let s=state();
    if s.slot.is_some()||s.control_linear!=0||s.diag_linear!=0||s.linear!=0||!s.dma.can_unload(){return 2;}
    let mut info=CardBusSlotInfo::ZERO;
    if unsafe{ath_cb_query(0,&mut info)}!=1||!eligible(&info)||info.rev!=0x32||
       info.bar0_phys!=0xf7e00000||info.card_bar0!=0xf7d00000||info.sec_bus!=2{return 5;}
    let mut io=map_localize::Platform;
    let r=map_localize::run(&mut io,&mut s.control_linear,info.bar0_lin);
    for (i,v) in r.into_iter().enumerate(){unsafe{core::ptr::write_unaligned(dst.add(i),v);}}
    0
}
/// Logical disconnect: hide the link and forget its session, but keep the
/// bridge claim, packet registrations, MMIO mapping and DMA lease intact.
#[unsafe(no_mangle)]
pub extern "C" fn ath_disconnect()->u32{
    if packet_api::ath_packet_callback_active()!=0{return 2;}
    let s=state();
    let held=s.dma.region();
    let Some(link)=s.link.take() else {
        if !s.dma.can_unload() && held.is_none(){return 7;}
        return s.pause.status(held);
    };
    // Any failure after hiding the link prevents claiming a normal
    // disconnect. The actual lease is not changed by this operation.
    s.pause=session::Pause::Fault;
    let Some(region)=held else{return 7;};
    if s.slot.is_none()||s.linear==0{return 7;}
    if s.dma.image_owned()&&arena::owned_region()!=Some(region){return 7;}
    let point=session::PausePoint{
        region,bssid:link.ap,channel:link.channel,rx_index:link.rx_index,
        group_replay:link.raw_rx.as_ref().map(ferric_ath5k::reconnect_rx::ReconnectRx::group_replay),
    };
    drop(link);
    let mut mmio=registers::Mmio(s.linear);
    ferric_ath5k::engine::set_irq_rx(&mut mmio,false);
    let mut io=dma_platform::ScanAdapter{mmio:&mut mmio,region};
    if !ferric_ath5k::transport::park_association(&mut io,region,s.info.srev){return 7;}
    s.pause=session::Pause::Parked(point);
    s.pause.status(held)
}
#[unsafe(no_mangle)]
pub extern "C" fn ath_shutdown()->u32{
    let s=state();
    if s.dma.image_owned(){return 7;}
    if s.control_linear!=0{
        if unsafe{ath_unmap(s.control_linear)}==0{return 7;}
        s.control_linear=0;
    }
    let Some(slot)=s.slot else{return 0;};
    if packet_api::ath_packet_busy()!=0{return 2;}
    // Disable application data before attempting shutdown, even on failure.
    s.link=None;
    // A partially completed shutdown must never permit another DMA start.
    s.info.stage=0;
    if !s.dma.can_unload(){
        let mut io=dma_platform::Platform{slot,mmio:registers::Mmio(s.linear),fail:0,radio_plan:dma_platform::RadioPlan::Legacy};
        if s.dma.shutdown(&mut io).is_err(){return 7;}
    }
    if unsafe{ath_cb_master(slot,0)}!=0{return 7;}
    if s.diag_linear!=0{
        if unsafe{ath_unmap(s.diag_linear)}==0{return 7;}
        s.diag_linear=0;
    }
    if s.linear!=0{
        // No keys were installed on a probe-only path; never write into an
        // invalid BAR during partial initialization cleanup.
        if s.info.srev!=0&&s.info.srev!=u32::MAX&&s.info.mac_ok!=0 {
            let mut mmio=registers::Mmio(s.linear);
            if mmio.read(0x4020)!=s.info.srev{return 7;}
            ferric_ath5k::transport::ar2413_clear_keycache(&mut mmio);
        }
        if unsafe{ath_unmap(s.linear)}==0{return 7;}
        s.linear=0;
    }
    if unsafe{ath_cb_release(slot)}!=0{return 7;}
    s.slot=None;s.pause=session::Pause::None;s.info=WifiProbeInfo::ZERO;s.scan=WifiScanResult::ZERO;0
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn rejects_discovery_only(){assert!(!eligible(&CardBusSlotInfo::ZERO));assert_eq!(ath_probe(2),1);assert_eq!(ath_probe(0),5);assert_eq!(ath_shutdown(),0);}
    #[test]fn requires_exact_powered_child(){let mut i=CardBusSlotInfo::ZERO;i.present=1;i.stage=5;i.card_present=1;i.is_cardbus=1;i.powered_3v3=1;i.card_vid=0x168c;i.card_did=0x001a;i.card_bar0=0xf7d00000;assert!(eligible(&i));i.card_did=0x001b;assert!(!eligible(&i));}
}
