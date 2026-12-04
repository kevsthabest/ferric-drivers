//! Standalone packet API; no Intel hardware dependencies.
//! All calls serialized by the Jemm bridge; callbacks run outside Rust.
use core::cell::UnsafeCell;
use ferric_ath5k::dma::WIFI_DMA_SIZE;
use ferric_packet::{Error as FilterError, Receivers, dos_buffer::{LinearSpan, client_span}, receive::{Destination, ReceiveCycle, Reply, Request}};
use crate::{ath_send_internal,ath_receive_internal,state};
const EDI:usize=0;const ESI:usize=1;const EBX:usize=4;const EDX:usize=5;const ECX:usize=6;const EAX:usize=7;const FLAGS:usize=12;const ES:usize=15;const DS:usize=16;
struct Packet{regs:Receivers<4>,mode:u16,frame:[u8;1600],cycle:ReceiveCycle,stats:[u32;7]}
impl Packet{const fn new()->Self{Self{regs:Receivers::new(),mode:3,frame:[0;1600],cycle:ReceiveCycle::new(),stats:[0;7]}}}
struct Cell(UnsafeCell<Packet>);unsafe impl Sync for Cell{}
static PACKET:Cell=Cell(UnsafeCell::new(Packet::new()));
#[cfg(not(test))]
unsafe extern "C"{fn ath_packet_stub_segment()->u32;}
#[cfg(test)]
unsafe fn ath_packet_stub_segment()->u32{0}
fn packet()->&'static mut Packet{unsafe{&mut *PACKET.0.get()}}
fn checked_client(seg:u16,off:u16,len:usize,dma_base:Option<u32>,stub_seg:u32)->Option<u32>{
    let span=client_span(seg,off,len,&[])?;
    if let Some(base)=dma_base{
        // Fail closed if a provider reports an impossible protected range.
        if span.overlaps(LinearSpan::new(base,WIFI_DMA_SIZE)?){return None;}
    }
    if stub_seg!=0{
        let base=u32::from(u16::try_from(stub_seg).ok()?)<<4;
        if span.overlaps(LinearSpan::new(base,512)?){return None;}
    }
    Some(span.base())
}
fn linear(seg:u32,off:u32,len:usize)->Option<u32>{
    checked_client(seg as u16,off as u16,len,state().dma.region().map(|r|r.linear),unsafe{ath_packet_stub_segment()})
}
fn word(c:&mut [u32;19],i:usize,v:u32){c[i]=(c[i]&0xffff0000)|(v&0xffff);}
fn error(c:&mut [u32;19],code:u32){c[EDX]=(c[EDX]&!0xff00)|(code<<8);c[FLAGS]|=1;}
fn copy_out(dst:u32,src:&[u8]){for (i,b) in src.iter().enumerate(){unsafe{core::ptr::write_volatile((dst as usize+i)as *mut u8,*b)}}}
fn active(p:&Packet,h:usize)->bool{p.regs.receiver(h).is_some()}
#[unsafe(no_mangle)]
pub extern "C" fn ath_packet_busy()->u32{u32::from(packet().cycle.active_handle().is_some()||packet().regs.busy())}
#[unsafe(no_mangle)]
pub extern "C" fn ath_packet_ready()->u32{u32::from(state().link.is_some())}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_packet_api(client:*mut u32)->u32{
    let c=unsafe{&mut *client.cast::<[u32;19]>()};let p=packet();
    let func=(c[EAX]>>8)&255;let al=c[EAX]&255;let h=(c[EBX]&65535)as usize;
    c[FLAGS]&=!1;
    // Permit release even after link loss so the driver can unload.
    if state().link.is_none()&&func!=3{error(c,11);return 1;}
    match func{
        1 if al==255=>{c[EAX]=(c[EAX]&!255)|2;word(c,EBX,0x101);word(c,ECX,0x100);word(c,EDX,1);let stub=unsafe{ath_packet_stub_segment()};word(c,DS,stub);word(c,ESI,0x20);}
        2=>{
            if al!=1{error(c,2);return 1;}
            if c[EDX]&255!=0{error(c,4);return 1;}
            let filter=match c[ECX]&65535{0=>None,2=>{
                let Some(l)=linear(c[DS],c[ESI],2)else{error(c,5);return 1;};
                Some(u16::from_be_bytes([unsafe{core::ptr::read_volatile(l as *const u8)},unsafe{core::ptr::read_volatile((l+1)as *const u8)}]))
            },_=>{error(c,5);return 1;}};
            if linear(c[ES],c[EDI],1).is_none(){error(c,5);return 1;}
            let receiver=((c[ES]&65535)<<16)|(c[EDI]&65535);
            match p.regs.register(filter,receiver){
                Ok(handle)=>word(c,EAX,handle as u32),
                Err(FilterError::Conflict)=>{error(c,10);return 1;},
                Err(_)=>{error(c,9);return 1;},
            }
        }
        3=>{
            let in_flight=p.cycle.active_handle();
            match p.regs.release(h,in_flight){
                Ok(())=>{},
                Err(FilterError::ReceiverBusy)=>error(c,13),
                Err(_)=>error(c,1),
            }
        }
        4=>{
            let len=(c[ECX]&65535)as usize;
            let Some(l)=linear(c[DS],c[ESI],len)else{error(c,12);return 1;};
            if !(14..=1514).contains(&len)||unsafe{ath_send_internal(l as *const u8,len as u32)}!=0{p.stats[5]=p.stats[5].wrapping_add(1);error(c,12);}
            else{p.stats[1]=p.stats[1].wrapping_add(1);p.stats[3]=p.stats[3].wrapping_add(len as u32);}
        }
        5=>error(c,7),
        6=>{if h!=0&&!active(p,h){error(c,1);return 1;}if c[ECX]&65535<6{error(c,9);return 1;}let Some(l)=linear(c[ES],c[EDI],6)else{error(c,9);return 1;};copy_out(l,&state().info.mac);word(c,ECX,6);}
        7=>{if !active(p,h){error(c,1);}} // no reset of live leased descriptors
        0x0a=>{let Some(l)=linear(c[DS],c[ESI],14)else{error(c,9);return 1;};copy_out(l,&[1,1,14,6,0xdc,5,0,0,8,0,1,0,0x60,0]);}
        0x14=>{if !active(p,h){error(c,1);}else if !(1..=3).contains(&(c[ECX]&65535)){error(c,8);}else{p.mode=(c[ECX]&65535)as u16;}}
        0x15=>{if !active(p,h){error(c,1);}else{word(c,EAX,u32::from(p.mode));}}
        0x18=>{if !active(p,h){error(c,1);return 1;}let Some(l)=linear(c[DS],c[ESI],28)else{error(c,9);return 1;};for(i,v)in p.stats.iter().enumerate(){copy_out(l+(i*4)as u32,&v.to_le_bytes());}}
        _=>error(c,11)
    }
    1
}
fn upcall_words(request:Request,dest:Option<Destination>)->[u32;8]{
    let (stage,seg,off)=match dest{Some(d)=>(1,u32::from(d.segment),u32::from(d.offset)),None=>(0,0,0)};
    [request.receiver.receiver,stage,request.length as u32,request.receiver.handle as u32,seg,off,0,0]
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_upcall_next(out:*mut u32)->u32{
    let p=packet();let o=unsafe{&mut *out.cast::<[u32;8]>()};
    if let Some(done)=p.cycle.completion(){
        *o=upcall_words(done.request,Some(done.destination));
        return 1;
    }
    if p.cycle.active_handle().is_some()||state().link.is_none(){return 0;}
    let n=unsafe{ath_receive_internal(p.frame.as_mut_ptr(),1600)}as usize;
    if !(14..=1514).contains(&n){return 0;}
    if let Some(request)=p.regs.route(p.mode,&p.frame[..n]).and_then(|target|p.cycle.start(target,n)){
        *o=upcall_words(request,None);
        1
    }else{p.stats[6]=p.stats[6].wrapping_add(1);0}
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ath_upcall_after(out:*const u32){
    let p=packet();let o=unsafe{&*out.cast::<[u32;8]>()};
    let frame=&p.frame;
    match p.cycle.reply(Destination{segment:o[4] as u16,offset:o[5] as u16},|dest,len|{
        let Some(l)=linear(u32::from(dest.segment),u32::from(dest.offset),len)else{return false;};
        copy_out(l,&frame[..len]);
        true
    }){
        Reply::Copied(len)=>{
            p.stats[0]=p.stats[0].wrapping_add(1);p.stats[2]=p.stats[2].wrapping_add(len as u32);
        },
        Reply::Dropped=>p.stats[6]=p.stats[6].wrapping_add(1),
        Reply::Finished|Reply::NoPending=>{},
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn bridge_keeps_the_legacy_callback_word_order(){
        let request=Request{receiver:ferric_packet::Delivery{handle:2,receiver:0x12345678},length:60};
        assert_eq!(upcall_words(request,None),[0x12345678,0,60,2,0,0,0,0]);
        assert_eq!(upcall_words(request,Some(Destination{segment:0x7654,offset:0x3210})),[0x12345678,1,60,2,0x7654,0x3210,0,0]);
    }
    #[test]fn client_range_preserves_provider_exclusions(){
        assert_eq!(checked_client(0x1000,0x3fff,2,Some(0x10000),0),None);
        assert_eq!(checked_client(0x1000,0x4000,2,Some(0x10000),0),Some(0x14000));
        assert_eq!(checked_client(0x2000,511,2,None,0x2000),None);
        assert_eq!(checked_client(0x2000,512,2,None,0x2000),Some(0x20200));
        assert_eq!(checked_client(0x1000,0,2,Some(u32::MAX-4),0),None);
        assert_eq!(checked_client(0x1000,0,2,None,0x10000),None);
    }
    #[test]fn buffer_limits(){assert_eq!(linear(0,0,6),None);assert_eq!(linear(0xa000,0,6),None);assert_eq!(linear(0x1000,0xffff,2),None);assert_eq!(linear(0x1000,0,6),Some(0x10000));}
    #[test]fn handle_bounds(){let mut p=Packet::new();assert!(!active(&p,0));assert!(!active(&p,5));assert_eq!(p.regs.register(None,1),Ok(1));assert!(active(&p,1));}
}

#[unsafe(no_mangle)]
pub extern "C" fn ath_stub_validate(seg:u32)->u32{
    if seg>0xffff{return 0;}
    u32::from(linear(seg,0,512).is_some())
}
