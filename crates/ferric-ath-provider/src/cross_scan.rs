//! Foreground passive scan on an owned, parked AR2413 lease.
//! Do not reset hardware, rewrite RXDP, initialize the ring, or release DMA.
use ferric_ath5k::{dma::{Region,RX_BUF_SIZE,RX_DESC_COUNT},engine,radio,
    scan::{recovery_beacon_diagnostic,RecoveryBeacon},transport::{self,Transport,TransportIo}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Failure { UnsafeState, NoCandidate(u16) }

#[derive(Default)]
struct Counts{rx:u8,ssid:u8,channel:u8,eligible:u8}
impl Counts{
    fn add(&mut self,b:RecoveryBeacon)->Option<([u8;6],u16)>{
        fn inc(n:&mut u8){*n=(*n+1).min(15);}
        inc(&mut self.rx);
        match b{
            RecoveryBeacon::Other=>None,
            RecoveryBeacon::SsidRejected=>{inc(&mut self.ssid);None},
            RecoveryBeacon::ChannelRejected=>{inc(&mut self.ssid);inc(&mut self.channel);None},
            RecoveryBeacon::Eligible(ap,seq)=>{
                inc(&mut self.ssid);inc(&mut self.eligible);Some((ap,seq))
            }
        }
    }
    fn packed(&self)->u16{
        (u16::from(self.rx)<<12)|(u16::from(self.ssid)<<8)
            |(u16::from(self.channel)<<4)|u16::from(self.eligible)
    }
}

fn pause_rx(io:&mut impl TransportIo)->bool{
    // Even if the PCU readback fails, request the DMA stop and retain the arena.
    let pcu=radio::ar2413_retained_pcu_rx(io,false);
    let stopped=engine::stop_rx(io).is_ok();
    pcu&&stopped
}

pub(crate) fn find(io:&mut impl TransportIo,region:Region,sta:[u8;6],old:[u8;6],
    index:&mut usize,ssid:&[u8],srev:u32)->Result<([u8;6],u8),Failure>{
    use Failure::*;
    if srev!=0x78||io.read(0x4020)!=srev||*index>=RX_DESC_COUNT
        ||!engine::mask_irqs(io)||!transport::tx_slot_retired(io,region){return Err(UnsafeState);}
    if !pause_rx(io)||!radio::ar2413_beacon_only(io){return Err(UnsafeState);}
    let scan=(||{
        let mut frame=[0u8;RX_BUF_SIZE];
        let mut first=None;
        let mut counts=Counts::default();
        let mut lone=None;
        // At most one extra listen, and only after one qualifying beacon
        // across the full sweep. Never try another sweep or handshake.
        for slot in 1..=12 {
            let confirming=slot==12;
            let (ch,mut sample)=if confirming{
                if first.is_some()||counts.eligible!=1{break;}
                let Some((channel,peer,seq))=lone else{break;};
                (channel,Some((peer,seq)))
            }else{(slot,None)};
            if io.read(0x4020)!=srev||!radio::ar2413_set_channel_2g(io,2407+5*u16::from(ch)){
                return Err(UnsafeState);
            }
            let mut t=Transport{io:&mut *io,region,sta,ap:old,rx_index:*index};
            // Discard already-completed old-channel data before receiving.
            // Bounded polling never claims a stop is proof of drained writes.
            for _ in 0..RX_DESC_COUNT {
                if t.receive_retained(&mut frame).map_err(|_|UnsafeState)?.is_none(){break;}
            }
            if !engine::resume_retained_rx(t.io,region)
                ||!radio::ar2413_retained_pcu_rx(t.io,true){return Err(UnsafeState);}
            for _ in 0..240 {
                if !t.io.delay_ms(1){return Err(UnsafeState);}
                let Some(n)=t.receive_retained(&mut frame).map_err(|_|UnsafeState)?else{continue;};
                let Some((peer,seq))=counts.add(recovery_beacon_diagnostic(&frame[..n-4],ch,ssid))else{continue;};
                if let Some((p,last))=sample {
                    if p==peer&&(1..0x800).contains(&(seq.wrapping_sub(last)&0xfff)){
                        if confirming||peer==old{first=Some((peer,ch));break;}
                        if first.is_none(){first=Some((peer,ch));}
                    }
                }
                // A revisit must confirm the original single beacon,
                // not substitute a different peer or duplicate sequence.
                if confirming{continue;}
                if counts.eligible==1{lone=Some((ch,peer,seq));}
                sample=Some((peer,seq));
            }
            *index=t.rx_index;
            if !pause_rx(io){return Err(UnsafeState);}
            if first.is_some_and(|(peer,_)|peer==old){break;}
        }
        first.ok_or_else(||NoCandidate(counts.packed()))
    })();
    let (ap,ch)=match scan{
        Ok(v)=>v,
        Err(e)=>{let _=pause_rx(io);return Err(e);}
    };
    // Still parked with no old keys. Restore ordinary receive policy only
    // after retuning, then start DMA at the same verified in-ring pointer.
    if io.read(0x4020)!=srev||!radio::ar2413_set_channel_2g(io,2407+5*u16::from(ch))
        ||!radio::ar2413_leave_beacon_only(io)||!engine::resume_retained_rx(io,region)
        ||!radio::ar2413_retained_pcu_rx(io,true){
        let _=pause_rx(io);
        return Err(UnsafeState);
    }
    Ok((ap,ch))
}

#[cfg(test)]
mod tests{
    use super::*;
    use ferric_ath5k::{registers::RegisterIo,scan::ScanIo,dma::{TX_DESC_OFF,RX_DESC_STRIDE}};
    use std::collections::BTreeMap;

    const OLD:[u8;6]=[2,1,2,3,4,5];
    const NEW:[u8;6]=[2,6,7,8,9,10];
    struct Model{
        regs:BTreeMap<usize,u32>, count:u8, emits:bool, sequence:u16, pending:bool, passive_starts:u8,
        first_limit:u16, revisit:Option<([u8;6],u16)>, revisit_emitted:bool,
    }
    impl Model{
        fn new(emits:bool,ptr:u32)->Self{
            Self{regs:BTreeMap::from([(0x4020,0x78),(0x0c,ptr),(8,4)]),
                count:0,emits,sequence:0,pending:false,passive_starts:0,first_limit:2,revisit:None,revisit_emitted:false}
        }
    }
    impl RegisterIo for Model{
        fn read(&mut self,o:usize)->u32{
            if o==0x9860{0}else{*self.regs.get(&o).unwrap_or(&0)}
        }
        fn write(&mut self,o:usize,v:u32){
            assert_ne!(o,0x0c,"must not rewrite RXDP");
            if o==8&&v==0x20 {self.regs.insert(o,0);return;}
            if o==0x989c {
                assert_eq!(self.regs[&8],0);
                assert_ne!(self.regs[&0x8048]&0x20,0);
                self.count+=1;
                assert!(self.count<=13);
            }
            if o==8&&v==4&&self.regs[&0x803c]==0x10{
                assert_eq!(self.regs[&0x8048]&6,6);
                self.passive_starts+=1;
            }
            self.regs.insert(o,v);
        }
        fn delay_ms(&mut self,_:u32)->bool{
            if self.regs[&8]!=4{return true;}
            if self.emits&&self.count==6&&self.sequence<self.first_limit {
                self.sequence+=1;
                self.pending=true;
            }else if self.count==12&&self.passive_starts==12&&!self.revisit_emitted{
                if let Some((_,seq))=self.revisit{
                    self.sequence=seq;
                    self.revisit_emitted=true;
                    self.pending=true;
                }
            }
            true
        }
    }
    impl ScanIo for Model{
        fn dma_read(&mut self,o:usize)->u32{
            if o==TX_DESC_OFF+4 {return 0;}
            if self.pending {
                if o==20{return 3;}
                if o==16{return 70;}
            }
            0
        }
        fn dma_write(&mut self,o:usize,v:u32){
            assert!(matches!(o%RX_DESC_STRIDE,12|16|20));
            if o==20 {assert_eq!(v,0);self.pending=false;}
        }
        fn copy_frame(&mut self,_:usize,d:&mut [u8])->bool{
            d.fill(0);d[0]=0x80;d[4..10].fill(0xff);
            let peer=if self.revisit_emitted{self.revisit.unwrap().0}else{NEW};
            d[10..16].copy_from_slice(&peer);d[16..22].copy_from_slice(&peer);
            d[22..24].copy_from_slice(&(self.sequence<<4).to_le_bytes());
            d[34]=0x10;
            d[36..44].copy_from_slice(&[0,3,b'L',b'a',b'b',3,1,6]);
            d[44..66].copy_from_slice(&[48,20,1,0,0,15,172,4,1,0,0,15,172,4,1,0,0,15,172,2,0,0]);
            true
        }
    }
    impl TransportIo for Model{
        fn copy_tx(&mut self,_:usize,_:&[u8])->bool{panic!("sweep must not transmit");}
    }

    #[test]
    fn picks_changed_peer_on_channel_six_without_writing_rxdp_or_tx(){
        let r=Region::new(0x20000,0x40000).unwrap();
        let mut m=Model::new(true,r.physical);
        assert_eq!(find(&mut m,r,OLD,OLD,&mut 0,b"Lab",0x78),Ok((NEW,6)));
        assert_eq!((m.passive_starts,m.regs[&0x0c]),(11,r.physical));
    }

    #[test]
    fn singleton_needs_a_fresh_matching_beacon_on_one_revisit(){
        let r=Region::new(0x20000,0x40000).unwrap();
        for (revisit,expect) in [
            (Some((NEW,2)),Ok((NEW,6))),
            (Some((NEW,1)),Err(Failure::NoCandidate(0x2202))),
            (Some((OLD,2)),Err(Failure::NoCandidate(0x2202))),
            (None,Err(Failure::NoCandidate(0x1101))),
        ] {
            let mut m=Model::new(true,r.physical);
            m.first_limit=1;
            m.revisit=revisit;
            assert_eq!(find(&mut m,r,OLD,OLD,&mut 0,b"Lab",0x78),expect);
            assert_eq!((m.passive_starts,m.regs[&0x0c]),(12,r.physical));
            assert_eq!(m.count,if expect.is_ok(){13}else{12});
        }
    }

    #[test]
    fn scan_counts_saturate_and_keep_matching_classes_separate(){
        use RecoveryBeacon::*;
        let mut c=Counts::default();
        for _ in 0..20{assert_eq!(c.add(Other),None);}
        assert_eq!(c.add(SsidRejected),None);
        assert_eq!(c.add(ChannelRejected),None);
        assert_eq!(c.add(Eligible(NEW,3)),Some((NEW,3)));
        assert_eq!(c.packed(),0xf311);
    }

    #[test]
    fn empty_sweep_or_invalid_rxdp_refuses_and_keeps_rx_stopped(){
        let r=Region::new(0x20000,0x40000).unwrap();
        for (ptr,expected) in [(r.physical,Failure::NoCandidate(0)),(0,Failure::UnsafeState)]{
            let mut m=Model::new(false,ptr);
            assert_eq!(find(&mut m,r,OLD,OLD,&mut 0,b"Lab",0x78),Err(expected));
            assert_eq!((m.regs[&8],m.regs[&0x0c]),(0,ptr));
        }
    }
}
