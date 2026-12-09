//! Hardware-independent WPA2-PSK connection orchestration.
//! Caller supplies fresh unpredictable SNonce and verified, leased hardware.
//! On failure caller must stop hardware and retain DMA until isolated.
use wifi_core::{frame,handshake::{Wpa2Handshake,HandshakeStep},wpa};
#[repr(C)]
#[derive(Copy, Clone)]
pub struct WifiConnectReq {
    pub ssid_len: u8,
    pub pass_len: u8,
    pub status: u8,
    pub channel: u8,
    pub bssid: [u8; 6],
    pub sta_mac: [u8; 6],
    pub ssid: [u8; 32],
    pub passphrase: [u8; 64],
    pub reserved: [u8; 48],
}

const _: () = {
    assert!(core::mem::size_of::<WifiConnectReq>() == 160);
};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Error{Invalid,Authentication,Association,Handshake,Transport,KeyInstall}
/// Descriptor-level observations only; no assertion about RF delivery.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
#[repr(u8)]
pub enum AuthTx{ NotSubmitted=1, NoDone=2, DoneNotOk=4, DoneOk=8, BadStatus=16, Unclassified=32 }
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct AuthTrace{
    pub tx:u8,
    pub rx:u8,
    /// Last valid completion with TX_OK clear, not necessarily the last attempt.
    pub last_failed_status0:Option<u32>,
}
pub trait LinkIo{
    /// Send a management or unencrypted EAPOL frame and report ACK.
    fn send(&mut self,frame:&[u8])->bool;
    /// Return the outcome and, on a valid failed completion, the raw TX status0.
    fn send_auth(&mut self,frame:&[u8])->(AuthTx,Option<u32>){
        (if self.send(frame){AuthTx::DoneOk}else{AuthTx::Unclassified},None)
    }
    /// Receive one FCS-stripped frame; None is timeout, Err is I/O fault.
    fn receive(&mut self,dst:&mut [u8],timeout_ms:u32)->Result<Option<usize>,Error>;
    fn set_aid(&mut self,aid:u16)->bool;
    fn install_keys(&mut self,tk:&[u8;16],gtk:&[u8;16],index:u8)->bool;
    fn install_keys_with_rsc(&mut self,tk:&[u8;16],gtk:&[u8;16],index:u8,_rsc:Option<u64>)->bool{
        self.install_keys(tk,gtk,index)
    }
}
pub struct Connected{pub aid:u16,pub sequence:u16,pub handshake:Wpa2Handshake,pub tk:[u8;16]}
fn response(io:&mut impl LinkIo,buf:&mut [u8],sta:&[u8;6],ap:&[u8;6],auth:bool,mut trace:Option<&mut AuthTrace>)->Result<Option<u16>,Error>{
    // Bound frame count as well as per-call timeout to tolerate a busy AP.
    for _ in 0..40{
        let Some(n)=io.receive(buf,10)? else{continue;};
        if n>buf.len(){return Err(Error::Transport);}
        if let Some(t)=trace.as_deref_mut(){t.rx|=1;}
        let f=&buf[..n];
        let Some((h,_))=frame::parse_header(f)else{continue;};
        if h.addr1!=*sta||h.addr2!=*ap||h.addr3!=*ap||h.protected||h.to_ds||h.from_ds{continue;}
        if auth{
            if h.frame_type==0&&h.subtype==11{
                if let Some(t)=trace.as_deref_mut(){t.rx|=2;}
                if let Some((seq,status))=frame::parse_auth_resp(f){
                    if seq==2&&status==0{return Ok(Some(0));}
                }
                if let Some(t)=trace.as_deref_mut(){t.rx|=4;}
            }
        }else if let Some((status,aid))=frame::parse_assoc_resp(f){
            if status==0&&aid&0x3fff!=0&&aid&0x3fff<=2007{return Ok(Some(aid&0x3fff));}
        }
    }
    Ok(None)
}
/// Domain-separated output from a private per-load seed and a never
/// repeated counter. Does not source entropy or change WPA2's own PRF.
pub fn snonce_for_attempt(
    seed:&[u8;32],sta:&[u8;6],ap:&[u8;6],counter:u64,
)->[u8;32]{
    let mut input=[0u8;20];
    input[..6].copy_from_slice(sta);
    input[6..12].copy_from_slice(ap);
    input[12..].copy_from_slice(&counter.to_le_bytes());
    let mut nonce=[0u8;32];
    wpa::prf(seed,b"Ferric standalone SNonce v1",&input,&mut nonce);
    nonce
}

pub fn connect(io:&mut impl LinkIo,sta:[u8;6],ap:[u8;6],ssid:&[u8],pass:&[u8],snonce:[u8;32])->Result<Connected,Error>{
    connect_observed(io,sta,ap,ssid,pass,snonce,&mut AuthTrace::default())
}
pub fn connect_observed(io:&mut impl LinkIo,sta:[u8;6],ap:[u8;6],ssid:&[u8],pass:&[u8],snonce:[u8;32],trace:&mut AuthTrace)->Result<Connected,Error>{
    *trace=AuthTrace::default();
    if ssid.is_empty()||ssid.len()>32||!(8..=63).contains(&pass.len())||snonce==[0;32]||
       sta==[0;6]||ap==[0;6]||sta[0]&1!=0||ap[0]&1!=0{return Err(Error::Invalid);}
    let mut tx=[0u8;256];let mut rx=[0u8;1600];let mut seq=1u16;
    let mut authenticated=false;
    for _ in 0..3{
        let n=frame::build_auth(&mut tx,&sta,&ap,seq);seq=(seq+1)&0xfff;
        let (sent,status0)=if n==0{(AuthTx::NotSubmitted,None)}else{io.send_auth(&tx[..n])};
        trace.tx|=sent as u8;
        if let (AuthTx::DoneNotOk,Some(word))=(sent,status0){
            if word!=u32::MAX&&word&1==0{trace.last_failed_status0=Some(word);}
        }
        if sent!=AuthTx::DoneOk{continue;}
        if response(io,&mut rx,&sta,&ap,true,Some(trace))?.is_some(){authenticated=true;break;}
    }
    if !authenticated{return Err(Error::Authentication);}
    let mut aid=None;
    for _ in 0..3{
        let n=frame::build_assoc_req_rsn(&mut tx,&sta,&ap,ssid,seq,true);seq=(seq+1)&0xfff;
        if n==0||!io.send(&tx[..n]){continue;}
        aid=response(io,&mut rx,&sta,&ap,false,None)?;
        if aid.is_some(){break;}
    }
    let aid=aid.ok_or(Error::Association)?;
    if !io.set_aid(aid){return Err(Error::Transport);}
    let pmk=wpa::derive_pmk(pass,ssid);
    let mut hs=Wpa2Handshake::new(pmk,sta,ap,snonce);
    let mut eth=[0u8;1600];let mut reply=[0u8;256];let mut outgoing=[0u8;270];let mut dot11=[0u8;320];
    for _ in 0..400{
        let Some(n)=io.receive(&mut rx,10)?else{continue;};
        if n>rx.len(){return Err(Error::Transport);}
        let Some((h,_))=frame::parse_header(&rx[..n])else{continue;};
        if h.addr1!=sta||h.addr2!=ap||!h.from_ds||h.to_ds||h.protected{continue;}
        let Some(n)=frame::decap_80211_to_eth(&mut eth,&rx[..n],&ap)else{continue;};
        if n<18||eth[..6]!=sta||eth[6..12]!=ap||eth[12..14]!=[0x88,0x8e]{continue;}
        let step=hs.process_eapol(&eth[14..n],&mut reply);
        let len=match step{
            HandshakeStep::Ignore=>continue,
            HandshakeStep::SendM2(n)=>n,
            HandshakeStep::SendM4{len,..}=>len,
            _=>return Err(Error::Handshake),
        };
        if len>reply.len(){return Err(Error::Handshake);}
        outgoing[..6].copy_from_slice(&ap);outgoing[6..12].copy_from_slice(&sta);
        outgoing[12..14].copy_from_slice(&[0x88,0x8e]);outgoing[14..14+len].copy_from_slice(&reply[..len]);
        let n=frame::encap_eth_to_80211(&mut dot11,&outgoing[..14+len],&ap,&sta,seq,None);
        seq=(seq+1)&0xfff;
        if n==0{return Err(Error::Handshake);}
        let mut ack=false;
        for _ in 0..3{if io.send(&dot11[..n]){ack=true;break;}}
        if !ack{return Err(Error::Transport);}
        if let HandshakeStep::SendM4{tk,gtk,gtk_idx,..}=step{
            if !(1..=3).contains(&gtk_idx)||!io.install_keys_with_rsc(&tk,&gtk,gtk_idx,hs.group_rsc()){return Err(Error::KeyInstall);}
            return Ok(Connected{aid,sequence:seq,handshake:hs,tk});
        }
    }
    Err(Error::Handshake)
}
#[cfg(test)]
mod tests{
    use super::*;
    struct Mock{tx:u32,rx:u32}
    impl LinkIo for Mock{
        fn send(&mut self,_:&[u8])->bool{self.tx+=1;true}
        fn receive(&mut self,_:&mut [u8],_:u32)->Result<Option<usize>,Error>{self.rx+=1;Ok(None)}
        fn set_aid(&mut self,_:u16)->bool{panic!()}
        fn install_keys(&mut self,_:&[u8;16],_:&[u8;16],_:u8)->bool{panic!()}
    }
    struct Observed{tx:AuthTx,reply:Option<[u8;30]>,polls:u32,sends:u32}
    impl LinkIo for Observed{
        fn send(&mut self,_:&[u8])->bool{panic!("association not expected")}
        fn send_auth(&mut self,_:&[u8])->(AuthTx,Option<u32>){
            self.sends+=1;
            (self.tx,if self.tx==AuthTx::DoneNotOk{
                // Later unclassifiable words must not replace the last valid word.
                Some([0x12,0x24,u32::MAX][self.sends as usize-1])
            }else{None})
        }
        fn receive(&mut self,dst:&mut [u8],_:u32)->Result<Option<usize>,Error>{
            self.polls+=1;
            Ok(self.reply.take().map(|f|{dst[..f.len()].copy_from_slice(&f);f.len()}))
        }
        fn set_aid(&mut self,_:u16)->bool{panic!()}
        fn install_keys(&mut self,_:&[u8;16],_:&[u8;16],_:u8)->bool{panic!()}
    }
    #[test]fn auth_trace_preserves_tx_gating_and_distinguishes_rejected_reply(){
        let sta=[2,1,2,3,4,5];let ap=[2,6,7,8,9,10];
        let mut reject=[0u8;30];
        reject[0]=0xb0;reject[4..10].copy_from_slice(&sta);
        reject[10..16].copy_from_slice(&ap);reject[16..22].copy_from_slice(&ap);
        reject[26]=2;reject[28]=13;
        let mut unrelated=reject;unrelated[10]^=2;
        for (tx,reply,rx,polls) in [(AuthTx::NotSubmitted,None,0,0),
                (AuthTx::NoDone,None,0,0),(AuthTx::DoneNotOk,None,0,0),
                (AuthTx::BadStatus,None,0,0),(AuthTx::DoneOk,None,0,120),
                (AuthTx::DoneOk,Some(unrelated),1,120),(AuthTx::DoneOk,Some(reject),7,120)]{
            let mut mock=Observed{tx,reply,polls:0,sends:0};let mut trace=AuthTrace{tx:255,rx:255,last_failed_status0:Some(0xfffe)};
            assert!(matches!(connect_observed(&mut mock,sta,ap,b"test",b"password",[1;32],&mut trace),Err(Error::Authentication)));
            assert_eq!(trace,AuthTrace{tx:tx as u8,rx,last_failed_status0:
                if tx==AuthTx::DoneNotOk{Some(0x24)}else{None}});
            assert_eq!((mock.polls,mock.sends),(polls,3));
        }
    }
    #[test]fn no_ap_has_bounded_retries(){let mut m=Mock{tx:0,rx:0};assert!(matches!(connect(&mut m,[2,1,2,3,4,5],[2,6,7,8,9,10],b"test",b"password",[1;32]),Err(Error::Authentication)));assert_eq!((m.tx,m.rx),(3,120));}
    #[test]fn reject_invalid_credentials_before_tx(){let mut m=Mock{tx:0,rx:0};assert!(matches!(connect(&mut m,[2,1,2,3,4,5],[2,6,7,8,9,10],b"test",b"short",[1;32]),Err(Error::Invalid)));assert_eq!(m.tx,0);}
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Rekey{Ignore,Reply(usize)}
/// Verify and unwrap the group key using the existing handshake replay floor.
/// Install only new keys; caller must terminate the session on send failure.
pub fn group_rekey(c:&mut Connected,eapol:&[u8],reply:&mut [u8],mut install:impl FnMut(&[u8;16],u8)->bool)->Result<Rekey,Error>{
    match c.handshake.process_eapol(eapol,reply){
        HandshakeStep::Ignore=>Ok(Rekey::Ignore),
        HandshakeStep::RotateGtk{gtk,gtk_idx,reply_len}=>{
            if !(1..=3).contains(&gtk_idx)||reply_len>reply.len()||!install(&gtk,gtk_idx){return Err(Error::KeyInstall);}
            Ok(Rekey::Reply(reply_len))
        }
        _=>Err(Error::Handshake)
    }
}
