//! Resident WPA2 connection over the shared polled transport.
use ferric_ath5k::{connection::{self,WifiConnectReq,Connected,Error,LinkIo},dma::{Region,initialize_rx},engine,radio,transport::{self,Transport,TransportIo},reconnect_rx::{GroupReplay,ReconnectRx}};
pub struct Link{pub channel:u8,pub connected:Connected,pub sta:[u8;6],pub ap:[u8;6],pub rx_index:usize,pub pn:u64,pub raw_rx:Option<ReconnectRx>,
    #[cfg(feature="foreground-recovery-review")]
    pub(crate) liveness:crate::liveness::Evidence,
    #[cfg(feature="foreground-recovery-review")]
    pub(crate) recovery_generation:u64,
    #[cfg(feature="foreground-auto-review")]
    pub(crate) return_gate:crate::return_gate::ReturnGate,
}
pub fn valid(r:&WifiConnectReq,n:&[u8;32])->bool{
    (1..=32).contains(&r.ssid_len)&&(8..=63).contains(&r.pass_len)&&(1..=11).contains(&r.channel)&&r.bssid!=[0;6]&&r.bssid[0]&1==0&&*n!=[0;32]
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
#[repr(u8)]
pub(crate) enum SessionFailure{
    Check=1, Quiesce=2, Tune=3, TxSetup=4, RxStart=5, Auth=6,
    Association=7, Handshake=8, KeyInstall=9, LinkTransport=10, LinkInput=11,
}
impl From<Error> for SessionFailure{
    fn from(error:Error)->Self{
        match error{
            Error::Invalid=>Self::LinkInput, Error::Authentication=>Self::Auth,
            Error::Association=>Self::Association, Error::Handshake=>Self::Handshake,
            Error::KeyInstall=>Self::KeyInstall, Error::Transport=>Self::LinkTransport,
        }
    }
}
pub(crate) fn establish(io:&mut impl TransportIo,region:Region,sta:[u8;6],req:&WifiConnectReq,snonce:[u8;32],trace:&mut connection::AuthTrace,radio_plan:crate::dma_platform::RadioPlan)->Result<Link,SessionFailure>{
    if !valid(req,&snonce){return Err(SessionFailure::Check);}
    if !engine::mask_irqs(io)||engine::stop_all(io).is_err(){return Err(SessionFailure::Quiesce);}
    // No reset after master enable. Direct init already calibrated the
    // selected channel; legacy paths still only retune here.
    if !radio_plan.finish(req.channel,|freq|radio::ar2413_set_channel_2g(io,freq)){
        return Err(SessionFailure::Tune);
    }
    #[cfg(feature="auto-beacon")]
    if matches!(radio_plan,crate::dma_platform::RadioPlan::Discover)&&!radio::ar2413_leave_beacon_only(io){
        return Err(SessionFailure::Quiesce);
    }
    if !transport::ar2413_init_tx_q0(io){return Err(SessionFailure::TxSetup);}
    transport::ar2413_clear_keycache(io);
    transport::ar2413_set_sta_bssid(io,&sta,&req.bssid,0);
    initialize_rx(region,|o,v|io.dma_write(o,v));
    crate::checkpoint::mark(crate::checkpoint::Stage::RxCall);
    if !engine::start_rx(io,region.physical){return Err(SessionFailure::RxStart);}
    crate::checkpoint::mark(crate::checkpoint::Stage::RxReturned);
    let mut t=Transport{io,region,sta,ap:req.bssid,rx_index:0};
    let connected=connection::connect_observed(&mut t,sta,req.bssid,&req.ssid[..usize::from(req.ssid_len)],&req.passphrase[..usize::from(req.pass_len)],snonce,trace)?;
    // Match Option 1 only after the first bench association and key install.
    // The retained ring, packet poller and all stock paths stay as they were.
    #[cfg(feature="packet-telemetry")]
    if radio_plan.uses_connected_filter()
        && !radio::ar2413_set_connected_rx_filter(t.io)
    {
        return Err(SessionFailure::LinkTransport);
    }
    #[cfg(feature="foreground-auto-review")]
    if !radio::ar2413_set_connected_rx_filter(t.io) || !radio::ar2413_allow_recovery_beacons(t.io) {
        return Err(SessionFailure::LinkTransport);
    }
    Ok(Link{channel:req.channel,connected,sta,ap:req.bssid,rx_index:t.rx_index,pn:1,raw_rx:None,
        #[cfg(feature="foreground-recovery-review")]
        liveness:crate::liveness::Evidence::new(),
        #[cfg(feature="foreground-recovery-review")]
        recovery_generation:0,
        #[cfg(feature="foreground-auto-review")]
        return_gate:crate::return_gate::ReturnGate::new(req.ssid,req.ssid_len),
    })
}
impl Link{
    #[cfg(feature="foreground-recovery-review")]
    pub(crate) fn with_generation(mut self, generation: u64) -> Self {
        self.recovery_generation = generation;
        self
    }
    pub fn send(&mut self,io:&mut impl TransportIo,region:Region,eth:&[u8])->bool{
        if !(14..=1514).contains(&eth.len())||eth[6..12]!=self.sta{return false;}
        let mut frame=[0u8;1600];
        let Some(n)=ferric_ath5k::packet::encap_and_protect_eth(&mut frame,eth,&self.ap,&self.sta,true,&self.connected.tk,&mut self.connected.sequence,&mut self.pn)else{return false;};
        let mut t=Transport{io,region,sta:self.sta,ap:self.ap,rx_index:self.rx_index};
        #[cfg(feature="foreground-recovery-review")]
        {
            use ferric_ath5k::connection::AuthTx;
            let (status, word) = t.transmit_report(&frame[..n], 0x0d);
            // Only the ordinary protected ToDS data path observes evidence;
            // internally generated EAPOL retries do not count as trials.
            if eth[12..14] != [0x88, 0x8e]
                && n >= 24 && frame[1] & 0x43 == 0x41 && frame[4..10] == self.ap
            { self.liveness.tx(status, word); }
            status == AuthTx::DoneOk
        }
        #[cfg(not(feature="foreground-recovery-review"))]
        { t.transmit(&frame[..n],0x0d) }
    }
    pub fn receive(&mut self,io:&mut impl TransportIo,region:Region,out:&mut [u8])->Result<Option<usize>,Error>{
        let mut raw=[0u8;1600];
        for _ in 0..ferric_ath5k::dma::RX_DESC_COUNT {
            let mut t=Transport{io,region,sta:self.sta,ap:self.ap,rx_index:self.rx_index};
            let result=t.receive_raw(&mut raw,0);self.rx_index=t.rx_index;
            let Some(n)=result?else{return Ok(None);};
            #[cfg(feature="foreground-recovery-review")]
            self.liveness.clean_receive(); // descriptor copied, not peer proof
            #[cfg(feature="foreground-auto-review")]
            self.return_gate.observe(&raw[..n], self.ap, self.channel, self.liveness.pending());
            let decoded=match &mut self.raw_rx {
                Some(rx)=>rx.receive(out,&mut raw[..n],&self.sta,&self.ap),
                None=>ferric_ath5k::packet::receive_eth(out,&raw[..n],&self.sta,&self.ap,true),
            };
            match decoded {
                Some((ferric_ath5k::packet::RxEthAction::Deliver,n))=>{
                    #[cfg(feature="foreground-recovery-review")]
                    self.liveness.peer_data();
                    return Ok(Some(n));
                },
                Some((ferric_ath5k::packet::RxEthAction::Eapol,n))=>{
                    let mut reply=[0u8;256];
                    let mut group=self.sta;group[0]|=1;
                    let mut rotation=None;
                    let step=connection::group_rekey(&mut self.connected,&out[14..n],&mut reply,|key,index|{
                        if self.raw_rx.is_some(){rotation=Some((*key,index));true}
                        else{transport::install_group_checked(io,index,key,&group)}
                    })?;
                    if let Some((key,index))=rotation{
                        let rx=self.raw_rx.as_mut().ok_or(Error::KeyInstall)?;
                        if !rx.rotate_group(key,index,self.connected.handshake.group_rsc()){
                            return Err(Error::KeyInstall);
                        }
                    }
                    if let connection::Rekey::Reply(n)=step{
                        let mut eth=[0u8;270];eth[..6].copy_from_slice(&self.ap);
                        eth[6..12].copy_from_slice(&self.sta);eth[12..14].copy_from_slice(&[0x88,0x8e]);
                        eth[14..14+n].copy_from_slice(&reply[..n]);
                        // Encrypt each retry with a fresh PN. Never reuse a nonce.
                        let mut ack=false;
                        for _ in 0..3{if self.send(io,region,&eth[..14+n]){ack=true;break;}}
                        if !ack{return Err(Error::Transport);}
                    }
                },
                _=>{}
            }
        }
        Ok(None)
    }
}

/// Non-secret reconnect coordinates only. No prior keys, nonce or PN.
pub struct PausePoint {
    pub region: Region,
    pub bssid: [u8;6],
    pub channel: u8,
    pub rx_index: usize,
    pub group_replay: Option<GroupReplay>,
}

struct RawHandshake<'a,T:TransportIo>{
    transport:Transport<'a,T>,
    swept:bool,
    previous:Option<GroupReplay>,
    rx:Option<ReconnectRx>,
}
impl<T:TransportIo> LinkIo for RawHandshake<'_,T>{
    fn send(&mut self,f:&[u8])->bool{self.transport.send(f)}
    fn receive(&mut self,dst:&mut [u8],ms:u32)->Result<Option<usize>,Error>{
        if self.swept { self.transport.receive_swept_handshake(dst,ms) }
        else { self.transport.receive(dst,ms) }
    }
    fn set_aid(&mut self,aid:u16)->bool{
        transport::set_retained_aid(self.transport.io,&self.transport.ap,aid)
    }
    fn install_keys(&mut self,_:&[u8;16],_:&[u8;16],_:u8)->bool{false}
    fn install_keys_with_rsc(&mut self,tk:&[u8;16],gtk:&[u8;16],index:u8,rsc:Option<u64>)->bool{
        self.rx=ReconnectRx::begin(*tk,*gtk,index,rsc,self.previous);
        self.rx.is_some()
    }
}

impl PausePoint{
    pub fn matches(&self,region:Region,req:&WifiConnectReq)->bool{
        self.region==region&&self.bssid==req.bssid&&self.channel==req.channel
            &&self.rx_index<ferric_ath5k::dma::RX_DESC_COUNT
    }
}

/// Stable ATHJOIN diagnostic numbers. Zero is reserved for untagged replies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum RejoinDetail {
    RetainedState = 1, Endpoint = 2, TxPending = 3, RawRxEntry = 4,
    Authentication = 5, Association = 6, Handshake = 7, Transport = 8,
    KeyInstall = 9, RawRxRestore = 10,
    #[cfg(feature="reconnect-bench")] ConnectedFilter = 11,
    InvalidInput = 12,
    #[cfg(feature="foreground-auto-review")]
    ScanNoPeer = 13,
    #[cfg(feature="foreground-auto-review")]
    ScanUnsafe = 14,
}
impl From<Error> for RejoinDetail {
    fn from(error: Error) -> Self {
        match error {
            Error::Invalid => Self::InvalidInput,
            Error::Authentication => Self::Authentication,
            Error::Association => Self::Association,
            Error::Handshake => Self::Handshake,
            Error::Transport => Self::Transport,
            Error::KeyInstall => Self::KeyInstall,
        }
    }
}
pub(crate) fn resume(
    io:&mut impl TransportIo,point:PausePoint,sta:[u8;6],req:&WifiConnectReq,
    snonce:[u8;32],srev:u32,target:([u8;6],u8),swept:bool,
)->Result<Link,RejoinDetail>{
    use RejoinDetail as D;
    if !valid(req,&snonce)||!point.matches(point.region,req){return Err(D::InvalidInput);}
    if srev==0||srev==u32::MAX||io.read(0x4020)!=srev{return Err(D::Endpoint);}
    if !transport::tx_slot_retired(io,point.region){return Err(D::TxPending);}
    if target.0!=point.bssid
        && !transport::retarget_parked_bssid(io,&point.bssid,&target.0,srev){return Err(D::Endpoint);}
    if !transport::enable_raw_rx(io,srev){return Err(D::RawRxEntry);}
    let t=Transport{io,region:point.region,sta,ap:target.0,rx_index:point.rx_index};
    let mut raw=RawHandshake{transport:t,swept,previous:point.group_replay,rx:None};
    let connected=connection::connect(&mut raw,sta,target.0,
        &req.ssid[..usize::from(req.ssid_len)],&req.passphrase[..usize::from(req.pass_len)],snonce)?;
    let rx=raw.rx.ok_or(D::KeyInstall)?;
    if !transport::enable_raw_rx(raw.transport.io,srev){return Err(D::RawRxRestore);}
    #[cfg(feature="reconnect-bench")]
    if !radio::ar2413_set_connected_rx_filter(raw.transport.io){return Err(D::ConnectedFilter);}
    #[cfg(feature="foreground-auto-review")]
    if !radio::ar2413_allow_recovery_beacons(raw.transport.io){return Err(D::ConnectedFilter);}
    Ok(Link{channel:target.1,connected,sta,ap:target.0,rx_index:raw.transport.rx_index,pn:1,raw_rx:Some(rx),
        #[cfg(feature="foreground-recovery-review")]
        liveness:crate::liveness::Evidence::new(),
        #[cfg(feature="foreground-recovery-review")]
        recovery_generation:0,
        #[cfg(feature="foreground-auto-review")]
        return_gate:crate::return_gate::ReturnGate::new(req.ssid,req.ssid_len),
    })
}

pub enum Pause { None, Fault, Parked(PausePoint) }
impl Pause {
    pub fn status(&self, held: Option<Region>) -> u32 {
        match self {
            Self::None if held.is_none() => 0,
            Self::Parked(p) if held == Some(p.region)
                && p.rx_index < ferric_ath5k::dma::RX_DESC_COUNT
                && (1..=11).contains(&p.channel) && p.bssid != [0;6] => 0,
            _ => 7,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_accepts_only_the_retained_bssid_channel_and_region(){
        let region=Region::new(0x20000,0x40000).unwrap();
        let point=PausePoint{region,bssid:[2;6],channel:6,rx_index:7,group_replay:None};
        let mut r=WifiConnectReq{ssid_len:1,pass_len:8,status:0,channel:6,bssid:[2;6],
            sta_mac:[4;6],ssid:[0;32],passphrase:[0;64],reserved:[0;48]};
        assert!(point.matches(region,&r));
        assert!(!point.matches(Region::new(0x24000,0x44000).unwrap(),&r));
        r.bssid=[6;6]; assert!(!point.matches(region,&r));
        r.bssid=[2;6]; r.channel=11; assert!(!point.matches(region,&r));
    }

    #[test]
    fn parked_status_requires_the_original_lease() {
        let region = Region::new(0x20000,0x40000).unwrap();
        let other = Region::new(0x24000,0x44000).unwrap();
        let p = Pause::Parked(PausePoint{region,bssid:[2;6],channel:6,rx_index:7,group_replay:None});
        assert_eq!(p.status(Some(region)),0);
        assert_eq!(p.status(None),7);
        assert_eq!(p.status(Some(other)),7);
        assert_eq!(Pause::None.status(None),0);
        assert_eq!(Pause::None.status(Some(region)),7);
        assert_eq!(Pause::Fault.status(Some(region)),7);
    }
}
