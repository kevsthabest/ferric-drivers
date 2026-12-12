//! Passive 2.4 GHz scanner with injected register and DMA interfaces.
//! The caller must own a live DMA lease, and must shut it down on every
//! result, including failure. No packet transmission is performed.
use crate::{dma::{Region,initialize_rx,RX_DESC_COUNT,RX_DESC_STRIDE,RX_BUF_BASE,RX_BUF_SIZE},engine,radio,registers::RegisterIo,decode_5212_rx_status};
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ScanEntry {
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: u8,
    pub has_rsn: u8,
    pub has_privacy: u8,
    pub ssid_len: u8,
    pub pad: u8,
    pub ssid: [u8; 32],
}

impl ScanEntry {
    pub const ZERO: Self = Self {
        bssid: [0; 6],
        channel: 0,
        rssi: 0,
        has_rsn: 0,
        has_privacy: 0,
        ssid_len: 0,
        pad: 0,
        ssid: [0; 32],
    };
}

/// Fixed 720-byte `#[repr(C)]` scan summary returned to `WSCAN.COM` via
/// JLM V86 API `AX=0x000B`.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct WifiScanResult {
    pub present: u8,
    pub stage: u8,
    pub ap_count: u8,
    pub reserved: u8,
    pub rx_total: u32,
    pub rx_ok: u32,
    pub beacons: u32,
    pub entries: [ScanEntry; 16],
}

impl WifiScanResult {
    pub const ZERO: Self = Self {
        present: 0,
        stage: 0,
        ap_count: 0,
        reserved: 0,
        rx_total: 0,
        rx_ok: 0,
        beacons: 0,
        entries: [ScanEntry::ZERO; 16],
    };

    pub fn record_beacon(&mut self, b: &wifi_core::frame::BeaconInfo<'_>, ch: u8, rssi: u8) {
        let count = (self.ap_count as usize).min(self.entries.len());
        for i in 0..count {
            if self.entries[i].bssid == b.bssid {
                if rssi > self.entries[i].rssi {
                    self.entries[i].rssi = rssi;
                }
                if self.entries[i].ssid_len == 0 && !b.ssid.is_empty() {
                    let n = b.ssid.len().min(32);
                    self.entries[i].ssid_len = n as u8;
                    self.entries[i].ssid[..n].copy_from_slice(&b.ssid[..n]);
                }
                return;
            }
        }
        if count >= self.entries.len() {
            return;
        }
        let mut e = ScanEntry::ZERO;
        e.bssid = b.bssid;
        e.channel = b.channel.unwrap_or(ch);
        e.rssi = rssi;
        e.has_rsn = u8::from(b.rsn.is_some());
        e.has_privacy = u8::from((b.capability & 0x0010) != 0);
        let n = b.ssid.len().min(32);
        e.ssid_len = n as u8;
        e.ssid[..n].copy_from_slice(&b.ssid[..n]);
        self.entries[count] = e;
        self.ap_count = (count + 1) as u8;
    }
}

const _: () = {
    assert!(core::mem::size_of::<ScanEntry>() == 44);
    assert!(core::mem::size_of::<WifiScanResult>() == 720);
};
pub trait ScanIo:RegisterIo{
    fn dma_read(&mut self,offset:usize)->u32;
    fn dma_write(&mut self,offset:usize,value:u32);
    /// Copy a completed DMA frame to a caller-owned buffer before recycling.
    fn copy_frame(&mut self,offset:usize,dst:&mut [u8])->bool;
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Error{Stop,Tune,Start,Timer,Buffer}
pub fn passive_scan(io:&mut impl ScanIo,r:Region,res:&mut WifiScanResult)->Result<(),Error>{
    *res=WifiScanResult::ZERO;res.present=1;res.stage=4;
    walk_beacons(io,r,false,|ch,dec,b|{
        res.rx_total=res.rx_total.wrapping_add(1);
        if dec.ok&&dec.len>=36&&usize::from(dec.len)<=RX_BUF_SIZE{
            res.rx_ok=res.rx_ok.wrapping_add(1);
        }
        if let Some(b)=b{
            res.beacons=res.beacons.wrapping_add(1);
            res.record_beacon(&b,ch,dec.rssi);
        }
    })?;
    res.stage=5;Ok(())
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Target{pub bssid:[u8;6],pub channel:u8,rssi:u8}

fn eligible(b:&wifi_core::frame::BeaconInfo<'_>,listen:u8,rssi:u8,ssid:&[u8])->Option<Target>{
    if ssid.is_empty()||ssid!=b.ssid||b.capability&0x10==0||b.bssid==[0;6]||b.bssid[0]&1!=0
        ||!b.rsn.is_some_and(wpa2_psk_ccmp){return None;}
    let channel=b.channel.unwrap_or(listen);
    (1..=11).contains(&channel).then_some(Target{bssid:b.bssid,channel,rssi})
}

/// RSN v1, group/pairwise CCMP and PSK AKM; required management-frame
/// protection is outside the standalone driver's current capabilities.
fn wpa2_psk_ccmp(rsn:&[u8])->bool{
    const CCMP:[u8;4]=[0,0x0f,0xac,4];
    const PSK:[u8;4]=[0,0x0f,0xac,2];
    fn suites(bytes:&[u8],want:[u8;4])->Option<(bool,&[u8])>{
        let count=u16::from_le_bytes(bytes.get(..2)?.try_into().ok()?) as usize;
        let end=2+4*count;
        let entries=bytes.get(2..end)?;
        Some((entries.chunks_exact(4).any(|s|s==want),&bytes[end..]))
    }
    if rsn.get(..6)!=Some(&[1,0,CCMP[0],CCMP[1],CCMP[2],CCMP[3]]){return false;}
    let Some((true,after_pair))=suites(&rsn[6..],CCMP)else{return false;};
    let Some((true,after_akm))=suites(after_pair,PSK)else{return false;};
    match after_akm{[]=>true,[lo,_,..]=>lo&0x40==0,_=>false}
}

/// Strict scheduling hint for an already-associated peer. Callers pass a
/// clean RX frame excluding FCS. No probe response, missing channel or
/// alternate BSSID is evidence of return; WPA2 still must succeed later.
pub fn recovery_beacon_sequence(frame:&[u8], ap:&[u8;6], channel:u8, ssid:&[u8])->Option<u16>{
    let (bssid,seq)=recovery_network_beacon(frame,channel,ssid)?;
    (bssid==*ap).then_some(seq)
}

/// A beacon-only candidate for a fresh WPA2 handshake on the current channel.
/// It carries no authority to retune the radio or to use previous link keys.
pub fn recovery_network_beacon(frame:&[u8], channel:u8, ssid:&[u8])->Option<([u8;6],u16)>{
    match recovery_beacon_diagnostic(frame,channel,ssid){
        RecoveryBeacon::Eligible(ap,seq)=>Some((ap,seq)),
        _=>None,
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum RecoveryBeacon { Other, SsidRejected, ChannelRejected, Eligible([u8;6],u16) }

/// Same strict test as the return hint, with non-secret rejection classes.
pub fn recovery_beacon_diagnostic(frame:&[u8],channel:u8,ssid:&[u8])->RecoveryBeacon{
    use RecoveryBeacon::*;
    if frame.get(..2)!=Some(&[0x80,0]){return Other;}
    let Some((hdr,_))=wifi_core::frame::parse_header(frame)else{return Other;};
    if hdr.addr1!=[0xff;6]||hdr.addr2!=hdr.addr3||hdr.seq&15!=0{return Other;}
    let Some(beacon)=wifi_core::frame::parse_beacon(frame)else{return Other;};
    if ssid.is_empty()||ssid!=beacon.ssid{return Other;}
    if beacon.channel!=Some(channel){return ChannelRejected;}
    if !eligible(&beacon,channel,0,ssid).is_some_and(|p|p.bssid==hdr.addr3){return SsidRejected;}
    Eligible(hdr.addr3,hdr.seq>>4)
}

fn prefer(old:Option<Target>,candidate:Target)->Option<Target>{
    // An explicit LE tie key avoids LLVM's lexicographic byte-array
    // comparator emitting BSWAP (not supported by the 386 build target).
    fn tie(t:Target)->u64{
        let [a,b,c,d,e,f]=t.bssid;
        u64::from_le_bytes([a,b,c,d,e,f,t.channel,0])
    }
    if old.is_none_or(|current|candidate.rssi>current.rssi||
        (candidate.rssi==current.rssi&&tie(candidate)<tie(current))){
        Some(candidate)
    }else{old}
}

/// Direct selection from each beacon, independently of the 16-row listing
/// cap. The caller initialized channel 1 and verified the passive RX policy.
pub fn find_wpa2_target(io:&mut impl ScanIo,r:Region,ssid:&[u8])->Result<Option<Target>,Error>{
    let mut best=None;
    walk_beacons(io,r,true,|ch,dec,b|{
        if let Some(found)=b.and_then(|b|eligible(&b,ch,dec.rssi,ssid)){best=prefer(best,found);}
    })?;
    Ok(best)
}

fn walk_beacons(io:&mut impl ScanIo,r:Region,beacons_only:bool,
    mut visit:impl FnMut(u8,crate::RxDescDecode,Option<wifi_core::frame::BeaconInfo<'_>>))->Result<(),Error>{
    let mut frame=[0u8;RX_BUF_SIZE];
    let result=(||{
        for ch in 1u8..=11{
            engine::stop_rx(io).map_err(|_|Error::Stop)?;
            if ch>1 && !radio::ar2413_set_channel_2g(io,2407+5*u16::from(ch)){return Err(Error::Tune);}
            initialize_rx(r,|o,v|io.dma_write(o,v));
            if !engine::start_rx(io,r.physical){return Err(Error::Start);}
            let mut idx=0;
            for _ in 0..150{
                if !io.delay_ms(1){return Err(Error::Timer);}
                let start=idx;
                for step in 0..RX_DESC_COUNT{
                    let cur=(start+step)%RX_DESC_COUNT;let o=cur*RX_DESC_STRIDE;
                    let stat1=io.dma_read(o+20);
                    if stat1&1==0{continue;}
                    let dec=decode_5212_rx_status(io.dma_read(o+16),stat1);
                    let beacon=if dec.ok&&dec.len>=36&&usize::from(dec.len)<=RX_BUF_SIZE{
                        let len=usize::from(dec.len);
                        if !io.copy_frame(RX_BUF_BASE+cur*RX_BUF_SIZE,&mut frame[..len]){
                            visit(ch,dec,None);return Err(Error::Buffer);
                        }
                        if !beacons_only||frame[0]&0xfc==0x80{
                            wifi_core::frame::parse_beacon(&frame[..len])
                        }else{None}
                    }else{None};
                    visit(ch,dec,beacon);
                    io.dma_write(o+12,RX_BUF_SIZE as u32);io.dma_write(o+16,0);io.dma_write(o+20,0);
                    idx=(cur+1)%RX_DESC_COUNT;
                }
            }
        }
        Ok(())
    })();
    engine::stop_rx(io).map_err(|_|Error::Stop)?;
    result
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn recovery_beacon_requires_exact_broadcast_peer_and_channel() {
        let ap=[2,3,4,5,6,7];
        let mut raw=[0u8;64];
        raw[0]=0x80;
        raw[4..10].fill(0xff);
        raw[10..16].copy_from_slice(&ap);
        raw[16..22].copy_from_slice(&ap);
        raw[22..24].copy_from_slice(&0x1230u16.to_le_bytes());
        raw[34]=0x10;
        let ies=[0,3,b'f',b'o',b'o',3,1,6,48,18,
            1,0,0,15,172,4,1,0,0,15,172,4,1,0,0,15,172,2];
        raw[36..].copy_from_slice(&ies);
        assert_eq!(recovery_beacon_sequence(&raw,&ap,6,b"foo"),Some(0x123));
        let newer=[2,9,4,5,6,7];
        raw[10..16].copy_from_slice(&newer);
        raw[16..22].copy_from_slice(&newer);
        assert_eq!(recovery_network_beacon(&raw,6,b"foo"),Some((newer,0x123)));
        assert_eq!(recovery_network_beacon(&raw,1,b"foo"),None);
        assert_eq!(recovery_network_beacon(&raw,6,b"bar"),None);
        assert_eq!(recovery_beacon_sequence(&raw,&ap,6,b"foo"),None);
        raw[10..16].copy_from_slice(&ap);
        raw[16..22].copy_from_slice(&ap);
        assert_eq!(recovery_beacon_sequence(&raw,&ap,1,b"foo"),None);
        assert_eq!(recovery_beacon_sequence(&raw,&ap,6,b"bar"),None);
        raw[10] ^= 2;
        assert_eq!(recovery_beacon_sequence(&raw,&ap,6,b"foo"),None);
        raw[10] ^= 2;
        raw[0]=0x50; // probe response isn't passive return evidence
        assert_eq!(recovery_beacon_sequence(&raw,&ap,6,b"foo"),None);
    }
    struct Mock{regs:[u32;4],dma:[u32;4096],starts:u32,delay_ok:bool,
        sample:Option<u8>,frame:[u8;66],retunes:u32}
    impl RegisterIo for Mock{
        fn read(&mut self,o:usize)->u32{match o{8=>self.regs[0],12=>self.regs[1],_=>0}}
        fn write(&mut self,o:usize,v:u32){match o{8=>{self.regs[0]=if v==4{self.starts+=1;4}else{0};},12=>self.regs[1]=v,
            0x989c=>{assert_eq!(self.regs[0],0);self.retunes+=1;},
            0x9814|0x98d8|0x9860=>assert_eq!(self.regs[0],0),
            _=>panic!("unexpected radio access {o:#x}")}}
        fn delay_ms(&mut self,_:u32)->bool{
            if self.starts==6&&self.regs[0]==4&&let Some(subtype)=self.sample.take(){
                self.frame[0]=subtype;
                self.frame[4..10].fill(0xff);
                self.frame[10..16].copy_from_slice(&[2,1,2,3,4,5]);
                self.frame[16..22].copy_from_slice(&[2,1,2,3,4,5]);
                self.frame[34]=0x10;
                self.frame[36..44].copy_from_slice(&[0,3,b'L',b'a',b'b',3,1,1]);
                self.frame[44..].copy_from_slice(&wifi_core::frame::WPA2_RSN_IE);
                self.dma[4]=66|(42<<20);self.dma[5]=3;
            }
            self.delay_ok
        }
    }
    impl ScanIo for Mock{
        fn dma_read(&mut self,o:usize)->u32{self.dma[o/4]}
        fn dma_write(&mut self,o:usize,v:u32){self.dma[o/4]=v;}
        fn copy_frame(&mut self,off:usize,dst:&mut [u8])->bool{
            if off!=RX_BUF_BASE||dst.len()!=self.frame.len(){return false;}
            dst.copy_from_slice(&self.frame);true
        }
    }
    fn fixture()->Mock{Mock{regs:[0;4],dma:[0;4096],starts:0,delay_ok:true,sample:None,frame:[0;66],retunes:0}}
    #[test]fn empty_scan_visits_eleven_channels_and_stops(){let mut m=fixture();let mut s=WifiScanResult::ZERO;assert_eq!(passive_scan(&mut m,Region::new(0x20000,0x30000).unwrap(),&mut s),Ok(()));assert_eq!((s.stage,s.ap_count,m.starts,m.regs[0]),(5,0,11,0));}
    #[test]fn timer_failure_stops_rx(){let mut m=fixture();m.delay_ok=false;let mut s=WifiScanResult::ZERO;assert_eq!(passive_scan(&mut m,Region::new(0x20000,0x30000).unwrap(),&mut s),Err(Error::Timer));assert_eq!(m.regs[0],0);}
    #[test]fn automatic_target_uses_advertised_channel_not_listen(){
        use wifi_core::frame::{BeaconInfo,WPA2_RSN_IE};
        let mut beacon=BeaconInfo{bssid:[2,1,2,3,4,5],capability:0x10,ssid:b"Exact",
            rsn:Some(&WPA2_RSN_IE[2..]),channel:Some(1)};
        assert_eq!(eligible(&beacon,6,42,b"Exact").unwrap().channel,1);
        beacon.channel=None;
        assert_eq!(eligible(&beacon,6,42,b"Exact").unwrap().channel,6);
        for ch in [0,12,255]{
            beacon.channel=Some(ch);assert_eq!(eligible(&beacon,6,42,b"Exact"),None);
        }
        beacon.channel=Some(1);
        assert_eq!(eligible(&beacon,6,42,b"exact"),None);
        beacon.bssid=[1,0,0,0,0,0];
        assert_eq!(eligible(&beacon,6,42,b"Exact"),None);
    }
    #[test]fn automatic_refuses_open_incompatible_and_truncated_rsn(){
        use wifi_core::frame::{BeaconInfo,WPA2_RSN_IE};
        let good=&WPA2_RSN_IE[2..];
        assert!(wpa2_psk_ccmp(good));
        for n in 0..good.len(){
            if n!=18{assert!(!wpa2_psk_ccmp(&good[..n]),"length {n}");}
        }
        let mut altered=*<&[u8;20]>::try_from(good).unwrap();
        altered[18]=0x40;
        assert!(!wpa2_psk_ccmp(&altered));
        altered[18]=0;altered[17]=8; // SAE without PSK
        assert!(!wpa2_psk_ccmp(&altered));
        let beacon=BeaconInfo{bssid:[2,1,2,3,4,5],capability:0,ssid:b"Exact",
            rsn:None,channel:Some(1)};
        assert_eq!(eligible(&beacon,6,42,b"Exact"),None);
    }
    #[test]fn strongest_selection_is_order_independent(){
        let a=Target{bssid:[2,1,2,3,4,5],channel:1,rssi:35};
        let b=Target{bssid:[2,1,2,3,4,6],channel:6,rssi:35};
        let c=Target{rssi:36,..b};
        assert_eq!(prefer(Some(a),b),Some(a));assert_eq!(prefer(Some(b),a),Some(a));
        assert_eq!(prefer(Some(a),c),Some(c));assert_eq!(prefer(Some(c),a),Some(c));
    }

    #[test]fn auto_scan_processes_real_beacon_layout_with_rx_stopped_at_each_hop(){
        let r=Region::new(0x20000,0x30000).unwrap();
        for (frame,expected) in [(0x80,Some(Target{bssid:[2,1,2,3,4,5],channel:1,rssi:42})),
                                 (0x50,None)]{
            let mut m=fixture();m.sample=Some(frame);
            assert_eq!(find_wpa2_target(&mut m,r,b"Lab"),Ok(expected));
            assert_eq!((m.starts,m.retunes,m.regs[0]),(11,10,0));
        }
    }

}
