//! DOS transaction boundary. Caller retains its allocation on status 7,
//! or on successful connection, until explicit shutdown succeeds.
use crate::{state,ath_scan,connect_internal,RetainReason,ath_reconnect,IMAGE_ARENA_TAG};
use ferric_ath5k::{connection::WifiConnectReq,scan::WifiScanResult,dma::WIFI_DMA_SIZE};

pub fn valid_dma_segment(seg:u32)->bool{
    (0x50..=0xffff).contains(&seg)&&(seg<<4)+WIFI_DMA_SIZE as u32<=0xa0000
}
fn buffer(seg:u32,off:u32,len:u32)->Option<u32>{
    if seg>0xffff||off>0xffff||len==0||off.checked_add(len)?>0x10000{return None;}
    let l=(seg<<4)+off;
    if l<0x500||l.checked_add(len)?>0xa0000{return None;}
    Some(l)
}
fn overlap(a:u32,n:u32,b:u32,m:u32)->bool{a<b+m&&b<a+n}
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_scan(dma:u32,seg:u32,off:u32)->u32{
    if !valid_dma_segment(dma){return 1;}
    let n=core::mem::size_of::<WifiScanResult>()as u32;
    let Some(dst)=buffer(seg,off,n)else{return 1;};
    if overlap(dst,n,dma<<4,WIFI_DMA_SIZE as u32){return 1;}
    if !state().dma.can_unload(){return 2;}
    state().scan=WifiScanResult::ZERO;
    let status=ath_scan(dma);
    unsafe{core::ptr::write_unaligned(dst as *mut WifiScanResult,state().scan)};
    status
}
/// The dispatcher checks link and packet vector ownership first.
#[cfg(feature="packet-telemetry")]
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_netdiag(seg:u32,off:u32)->u32{
    let Some(dst)=buffer(seg,off,core::mem::size_of::<crate::net_diag::Stats>() as u32)
        else{return 1;};
    unsafe { core::ptr::write_unaligned(dst as *mut crate::net_diag::Stats,crate::net_diag::snapshot()) };
    0
}
/// Combined 192-byte request: existing 160-byte ABI followed by 32 random
/// bytes of private seed from a trusted external generator. Wipe credentials in
/// caller memory on every accepted buffer, including a gated attempt.
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_connect(dma:u32,seg:u32,off:u32)->u32{
    let local=dma!=0&&dma!=IMAGE_ARENA_TAG;
    if local&&!valid_dma_segment(dma){return 1;}
    let Some(src)=buffer(seg,off,192)else{return 1;};
    if local&&overlap(src,192,dma<<4,WIFI_DMA_SIZE as u32){return 1;}
    if let Some(r)=state().dma.region(){if overlap(src,192,r.linear,WIFI_DMA_SIZE as u32){return 1;}}
    let mut req=unsafe{core::ptr::read_unaligned(src as *const WifiConnectReq)};
    let mut nonce=unsafe{core::ptr::read_unaligned((src+160)as *const [u8;32])};
    for i in 0..192{unsafe{core::ptr::write_volatile((src+i)as *mut u8,0)}}
    let mut reason=RetainReason::Unknown;
    #[cfg(feature="auto-beacon")]
    let auto=dma==IMAGE_ARENA_TAG&&req.channel==0&&req.bssid==[0;6];
    let status=if cfg!(feature="connect-checkpoints")&&(dma!=IMAGE_ARENA_TAG||!crate::checkpoint::eligible()){
        5
    }else if dma==0{ath_reconnect(&req,nonce,&mut None)}else{
        crate::checkpoint::mark(crate::checkpoint::Stage::Enter);
        #[cfg(feature="auto-beacon")]
        if auto{
            crate::connect_auto(&mut req,&nonce,&mut reason)
        }else{
            connect_internal(dma,&req,&nonce,&mut reason)
        }
        #[cfg(not(feature="auto-beacon"))]
        connect_internal(dma,&req,&nonce,&mut reason)
    };
    for b in &mut req.passphrase{unsafe{core::ptr::write_volatile(b,0)}}
    for b in &mut nonce{unsafe{core::ptr::write_volatile(b,0)}}
    if dma==IMAGE_ARENA_TAG{
        // Versioned diagnostics only. The existing number/flags ABI and the
        // rest of the wiped request are untouched. Do not write into an arena
        // acquired during this call.
        if cfg!(feature="connect-checkpoints")&&status==7&&
            !state().dma.region().is_some_and(|r|overlap(src,RETAIN_RESPONSE_LEN as u32,r.linear,WIFI_DMA_SIZE as u32)){
            if let Some(response)=retain_response(reason){
                // Write magic last so validation cannot see incomplete detail.
                for i in (0..RETAIN_RESPONSE_LEN).filter(|&i|i!=3).chain(core::iter::once(3)){
                    unsafe{core::ptr::write_volatile((src as usize+i)as *mut u8,response[i])}
                }
            }
        }
        #[cfg(feature="auto-beacon")]
        if auto&&(1..=11).contains(&req.channel)&&req.bssid!=[0;6]&&req.bssid[0]&1==0
            &&!state().dma.region().is_some_and(|r|overlap(src,22,r.linear,WIFI_DMA_SIZE as u32)){
            // Independent readback of the resolved target in an untouched
            // part of the wiped request; mark it valid only after writing.
            for (i,value) in core::iter::once(req.channel).chain(req.bssid).enumerate(){
                unsafe{core::ptr::write_volatile((src as usize+15+i)as *mut u8,value);}
            }
            unsafe{core::ptr::write_volatile((src as usize+14)as *mut u8,0xb1);}
        }
        crate::checkpoint::mark(crate::checkpoint::Stage::DosReturn);
    }
    status
}
/// Isolated manual rejoin. Unlike first connect this MUST use a parked
/// image lease and the existing packet vector; the DOS dispatcher owns the
/// vector check. The request is wiped before any attempted rejoin.
#[cfg(feature="reconnect-bench")]
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_rejoin(seg:u32,off:u32)->u32{
    let Some(src)=buffer(seg,off,192)else{return 1;};
    if let Some(r)=state().dma.region(){if overlap(src,192,r.linear,WIFI_DMA_SIZE as u32){return 1;}}
    let mut req=unsafe{core::ptr::read_unaligned(src as *const WifiConnectReq)};
    let mut nonce=unsafe{core::ptr::read_unaligned((src+160)as *const [u8;32])};
    for i in 0..192{unsafe{core::ptr::write_volatile((src+i)as *mut u8,0)}}
    let mut detail=None;
    let status=if !state().dma.image_owned()||!crate::checkpoint::eligible(){5}
        else if crate::packet_api::ath_packet_busy()!=0{2}
        else{ath_reconnect(&req,nonce,&mut detail)};
    for b in &mut req.passphrase{unsafe{core::ptr::write_volatile(b,0)}}
    for b in &mut nonce{unsafe{core::ptr::write_volatile(b,0)}}
    // Keep the low word, including ERRORLEVEL, exactly as before.
    // Version tag in the top byte; only 0x2e uses the optional detail word.
    if status==7 {
        if let Some(reason)=detail{return 0xa700_0007|((reason as u32)<<16);}
    }
    status
}
#[cfg(feature="foreground-recovery-review")]
const RECOVERY_READ_LEN: u32 = 192;

#[cfg(feature="foreground-recovery-review")]
fn recovery_buffer(seg: u32, off: u32, arenas: [Option<u32>;2], stub: Option<u32>) -> Option<u32> {
    let src = buffer(seg, off, RECOVERY_READ_LEN)?;
    if arenas.into_iter().flatten().any(|linear| overlap(src, RECOVERY_READ_LEN, linear, WIFI_DMA_SIZE as u32))
        || stub.is_some_and(|linear| overlap(src, RECOVERY_READ_LEN, linear, 512))
    {
        return None;
    }
    Some(src)
}

/// Query the current association generation, not a liveness result.
#[cfg(feature="foreground-recovery-review")]
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_recovery_generation(require_pending: u32) -> u64 {
    let s = state();
    if s.recovery_spent || !crate::verified_bench_endpoint(s) || !s.dma.image_owned()
        || !matches!(s.pause, crate::session::Pause::None) || !crate::checkpoint::eligible()
    { return 0; }
    s.link.as_ref()
        .filter(|link| match require_pending {
            0 => true,
            1 => link.liveness.pending(),
            #[cfg(feature="foreground-auto-review")]
            2 => link.return_gate.target(link.ap,link.liveness.pending()).is_some(),
            #[cfg(feature="foreground-auto-review")]
            3 => link.return_gate.baseline(),
            _ => false,
        })
        .map_or(0, |link| link.recovery_generation)
}

/// Validate the exact active SSID before starting the foreground watch.
/// A file-mode request has no BSSID/channel yet. Fill only those seven
/// bytes, using live association metadata and never a newly seen beacon.
/// No request credentials, hardware, or recovery state are changed.
#[cfg(feature="foreground-auto-review")]
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_recovery_profile(seg: u32, off: u32) -> u32 {
    let s = state();
    let arenas = [crate::arena::owned_region(), s.dma.region()].map(|r| r.map(|r| r.linear));
    let Some(src) = recovery_buffer(seg, off, arenas, crate::packet_api::stub_linear()) else {
        return 5;
    };
    if s.recovery_spent || !crate::verified_bench_endpoint(s) || !s.dma.image_owned()
        || !matches!(s.pause, crate::session::Pause::None) || !crate::checkpoint::eligible()
    { return 5; }
    let Some(link) = s.link.as_ref() else { return 5; };
    let byte = |n: u32| unsafe { core::ptr::read_volatile((src + n) as *const u8) };
    let generation: [u8; 8] = core::array::from_fn(|i| byte(112 + i as u32));
    if link.recovery_generation == 0 || generation != link.recovery_generation.to_le_bytes()
        || !(1..=11).contains(&link.channel) || link.ap == [0; 6] || link.ap[0] & 1 != 0
    { return 5; }
    let ssid = core::array::from_fn(|i| byte(16 + i as u32));
    if !link.return_gate.matches_network(&ssid, byte(0)) { return 6; }
    let channel = byte(3);
    let ap: [u8; 6] = core::array::from_fn(|i| byte(4 + i as u32));
    if channel != 0 || ap != [0; 6] {
        return if channel == link.channel && ap == link.ap { 0 } else { 5 };
    }
    for (i, value) in core::iter::once(link.channel).chain(link.ap).enumerate() {
        unsafe { core::ptr::write_volatile((src + 3 + i as u32) as *mut u8, value) };
    }
    0
}

/// Private-stack, CLI-held foreground DDB adapter. ASM rejects vector loss
/// and active callbacks before entry; recheck registered clients here.
#[cfg(feature="foreground-recovery-review")]
#[unsafe(no_mangle)]
pub extern "C" fn ath_dos_recover(seg: u32, off: u32) -> u32 {
    use crate::recovery::{Attempt, Status, run_on_liveness_signal};
    let arenas = [crate::arena::owned_region(), state().dma.region()].map(|r| r.map(|r| r.linear));
    let Some(src) = recovery_buffer(seg, off, arenas, crate::packet_api::stub_linear()) else { return 1; };
    let mut req = unsafe { core::ptr::read_unaligned(src as *const WifiConnectReq) };
    let mut nonce = unsafe { core::ptr::read_unaligned((src + 160) as *const [u8;32]) };
    for i in 0..RECOVERY_READ_LEN { unsafe { core::ptr::write_volatile((src + i) as *mut u8, 0) } }

    let status = if crate::packet_api::ath_packet_busy() != 0 { 2 }
        else if !crate::checkpoint::eligible() {
            if cfg!(feature="foreground-auto-review"){0xaa02_0005}else{5}
        }
        else if state().recovery_spent { 8 }
        else {
            let mut permit = Attempt::armed();
            // DDB caller is serialized with IRQs disabled on ath_r0_stack.
            let outcome = unsafe { run_on_liveness_signal(&mut permit, &req, &nonce) };
            match outcome {
                Status::NotAdmitted => 5,
                Status::AlreadyAttempted => 8,
                Status::ParkRefused | Status::RejoinRefused => {
                    state().recovery_spent = true;
                    7
                }
                Status::Recovered => {
                    state().recovery_spent = true;
                    0
                }
                #[cfg(feature="foreground-auto-review")]
                Status::AdmissionRefused(code) => 0xaa00_0005|(u32::from(code)<<16),
                #[cfg(feature="foreground-auto-review")]
                Status::ScanMiss(counts) => {
                    state().recovery_spent = true;
                    0xac00_0007|(u32::from(counts)<<8)
                }
                #[cfg(feature="foreground-auto-review")]
                Status::ScanRetained(code) => {
                    state().recovery_spent = true;
                    0xa900_0007|(u32::from(code)<<16)
                }
                #[cfg(feature="foreground-auto-review")]
                Status::RecoveredAlternate => {
                    state().recovery_spent = true;
                    0xa800_0000
                }
            }
        };
    for b in &mut req.passphrase { unsafe { core::ptr::write_volatile(b, 0) } }
    for b in &mut nonce { unsafe { core::ptr::write_volatile(b, 0) } }
    status
}

const RETAIN_RESPONSE_LEN:usize=14;
fn retain_response(reason:RetainReason)->Option<[u8;RETAIN_RESPONSE_LEN]>{
    // Byte 3 was the channel (1..11) in the incoming request.
    use crate::session::SessionFailure;
    let (class,detail,tx,rx,tag,status0)=match reason{
        RetainReason::Unknown=>return None,
        RetainReason::Start(check) => {
            let step=(check&0xff) as u8;
            if cfg!(feature="foreground-auto-review")&&(1..=9).contains(&step) {
                (1,step,if step==3{(check>>8) as u8}else{0},0,0xd6,None)
            }else{(1,0,0,0,0,None)}
        },
        RetainReason::SessionCleanup(SessionFailure::Auth,t)=>(2,6,t.tx,t.rx,0xd4,t.last_failed_status0),
        RetainReason::SessionCleanup(failure,_)=>(2,failure as u8,0,0,0,None),
        RetainReason::State=>(3,0,0,0,0,None),
        #[cfg(feature="auto-beacon")] RetainReason::NoAp=>(4,0,0,0,0,None),
        #[cfg(feature="auto-beacon")] RetainReason::ScanIo=>(5,0,0,0,0,None),
    };
    let mut r=[class,0x4b,0x52,0xa7,detail,0xd3,tx,rx,tag,0,0,0,0,0];
    if let Some(word)=status0.filter(|w|tx&4!=0&&*w!=u32::MAX&&w&1==0){
        r[9]=0xd5;
        r[10..14].copy_from_slice(&word.to_le_bytes());
    }
    Some(r)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(feature="foreground-recovery-review")]
    #[test]
    fn recovery_request_bounds_and_arena_overlap() {
        assert_eq!(recovery_buffer(0x100,0,[None;2],None), Some(0x1000));
        assert_eq!(recovery_buffer(0x20,0,[None;2],None), None);
        assert_eq!(recovery_buffer(0x100,0xff80,[None;2],None), None);
        assert_eq!(recovery_buffer(0x9ff0,0,[None;2],None), Some(0x9ff00));
        assert_eq!(recovery_buffer(0x9ff8,0,[None;2],None), None);
        assert_eq!(recovery_buffer(0x100,0,[Some(0x1080),None],None), None);
        assert_eq!(recovery_buffer(0x100,0,[Some(0x2000),None],None), Some(0x1000));
        assert_eq!(recovery_buffer(0x100,0,[None,Some(0x1080)],None), None);
        assert_eq!(recovery_buffer(0x100,0,[None;2],Some(0x1080)), None);
        assert_eq!(recovery_buffer(0x100,0,[None;2],Some(0x2000)), Some(0x1000));
    }
    #[test]fn retained_reply_has_distinct_nonsecret_codes(){
        assert_eq!(retain_response(RetainReason::Unknown),None);
        assert_eq!(retain_response(RetainReason::Start(0)),Some([1,0x4b,0x52,0xa7,0,0xd3,0,0,0,0,0,0,0,0]));
        use crate::session::SessionFailure::*;
        for (i,failure) in [Check,Quiesce,Tune,TxSetup,RxStart,Auth,Association,Handshake,
                            KeyInstall,LinkTransport,LinkInput].into_iter().enumerate(){
            assert_eq!(retain_response(RetainReason::SessionCleanup(failure,ferric_ath5k::connection::AuthTrace{tx:12,rx:7,last_failed_status0:Some(0x12345678)})),
                       Some([2,0x4b,0x52,0xa7,1+i as u8,0xd3,
                           if i==5{12}else{0},if i==5{7}else{0},if i==5{0xd4}else{0},
                           if i==5{0xd5}else{0},if i==5{0x78}else{0},if i==5{0x56}else{0},
                           if i==5{0x34}else{0},if i==5{0x12}else{0}]));
        }
        assert_eq!(retain_response(RetainReason::State),Some([3,0x4b,0x52,0xa7,0,0xd3,0,0,0,0,0,0,0,0]));
    }
    #[cfg(feature="foreground-auto-review")]
    #[test]fn start_detail_reply_keeps_class_status_and_existing_response_bounds(){
        for step in 1..=9{
            let r=retain_response(RetainReason::Start((9<<8)|step)).unwrap();
            assert_eq!(r,[1,0x4b,0x52,0xa7,step as u8,0xd3,if step==3{9}else{0},
                          0,0xd6,0,0,0,0,0]);
        }
        assert_eq!(retain_response(RetainReason::Start(10)),retain_response(RetainReason::Start(0)));
    }
    #[cfg(feature="auto-beacon")]
    #[test]fn distinguish_scan_miss_and_failure_without_claiming_release(){
        assert_eq!(&retain_response(RetainReason::NoAp).unwrap()[..4],b"\x04KR\xa7");
        assert_eq!(&retain_response(RetainReason::ScanIo).unwrap()[..4],b"\x05KR\xa7");
    }
    #[test]fn conventional_and_nonwrapping(){
        assert!(valid_dma_segment(0x2000));assert!(!valid_dma_segment(0));assert!(!valid_dma_segment(0x9c01));
        assert_eq!(buffer(0x2000,0xff80,192),None);assert_eq!(buffer(0xa000,0,1),None);
        assert!(overlap(0x20000,192,0x20000,16384));assert!(!overlap(0x24000,192,0x20000,16384));
    }
}
