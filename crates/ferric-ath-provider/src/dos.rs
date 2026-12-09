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
    let status=if cfg!(feature="connect-checkpoints")&&(dma!=IMAGE_ARENA_TAG||!crate::checkpoint::eligible()){
        5
    }else if dma==0{ath_reconnect(&req,nonce)}else{
        crate::checkpoint::mark(crate::checkpoint::Stage::Enter);
        connect_internal(dma,&req,&nonce,&mut reason)
    };
    for b in &mut req.passphrase{unsafe{core::ptr::write_volatile(b,0)}}
    for b in &mut nonce{unsafe{core::ptr::write_volatile(b,0)}}
    if dma==IMAGE_ARENA_TAG{
        // Versioned diagnostics only. The existing number/flags ABI and the
        // rest of the wiped request are untouched. Do not write into an arena
        // acquired during this call.
        if cfg!(feature="connect-checkpoints")&&status==7&&
            !state().dma.region().is_some_and(|r|overlap(src,9,r.linear,WIFI_DMA_SIZE as u32)){
            if let Some(response)=retain_response(reason){
                // Write magic last so validation cannot see incomplete detail.
                for i in [0,1,2,4,5,6,7,8,3]{
                    unsafe{core::ptr::write_volatile((src as usize+i)as *mut u8,response[i])}
                }
            }
        }
        crate::checkpoint::mark(crate::checkpoint::Stage::DosReturn);
    }
    status
}
fn retain_response(reason:RetainReason)->Option<[u8;9]>{
    // Byte 3 was the channel (1..11) in the incoming request.
    use crate::session::SessionFailure;
    let (class,detail,tx,rx,tag)=match reason{
        RetainReason::Unknown=>return None,
        RetainReason::Start=>(1,0,0,0,0),
        RetainReason::SessionCleanup(SessionFailure::Auth,t)=>(2,6,t.tx,t.rx,0xd4),
        RetainReason::SessionCleanup(failure,_)=>(2,failure as u8,0,0,0),
        RetainReason::State=>(3,0,0,0,0),
    };
    Some([class,0x4b,0x52,0xa7,detail,0xd3,tx,rx,tag])
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn retained_reply_has_distinct_nonsecret_codes(){
        assert_eq!(retain_response(RetainReason::Unknown),None);
        assert_eq!(retain_response(RetainReason::Start),Some([1,0x4b,0x52,0xa7,0,0xd3,0,0,0]));
        use crate::session::SessionFailure::*;
        for (i,failure) in [Check,Quiesce,Tune,TxSetup,RxStart,Auth,Association,Handshake,
                            KeyInstall,LinkTransport,LinkInput].into_iter().enumerate(){
            assert_eq!(retain_response(RetainReason::SessionCleanup(failure,ferric_ath5k::connection::AuthTrace{tx:9,rx:7})),
                       Some([2,0x4b,0x52,0xa7,1+i as u8,0xd3,
                           if i==5{9}else{0},if i==5{7}else{0},if i==5{0xd4}else{0}]));
        }
        assert_eq!(retain_response(RetainReason::State),Some([3,0x4b,0x52,0xa7,0,0xd3,0,0,0]));
    }
    #[test]fn conventional_and_nonwrapping(){
        assert!(valid_dma_segment(0x2000));assert!(!valid_dma_segment(0));assert!(!valid_dma_segment(0x9c01));
        assert_eq!(buffer(0x2000,0xff80,192),None);assert_eq!(buffer(0xa000,0,1),None);
        assert!(overlap(0x20000,192,0x20000,16384));assert!(!overlap(0x24000,192,0x20000,16384));
    }
}
