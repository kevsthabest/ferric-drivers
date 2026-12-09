//! Resident WPA2 connection over the shared polled transport.
use ferric_ath5k::{connection::{self,WifiConnectReq,Connected,Error},dma::{Region,initialize_rx},engine,radio,transport::{self,Transport,TransportIo}};
pub struct Link{pub channel:u8,pub connected:Connected,pub sta:[u8;6],pub ap:[u8;6],pub rx_index:usize,pub pn:u64}
pub fn valid(r:&WifiConnectReq,n:&[u8;32])->bool{
    (1..=32).contains(&r.ssid_len)&&(8..=63).contains(&r.pass_len)&&(1..=11).contains(&r.channel)&&r.bssid!=[0;6]&&r.bssid[0]&1==0&&*n!=[0;32]
}
pub fn establish(io:&mut impl TransportIo,region:Region,sta:[u8;6],req:&WifiConnectReq,snonce:[u8;32])->Result<Link,Error>{
    if !valid(req,&snonce){return Err(Error::Invalid);}
    if !engine::mask_irqs(io)||engine::stop_all(io).is_err(){return Err(Error::Transport);}
    // DMA is already leased. Use channel tuning, not another PCI reset
    // which could invalidate the verified master/bridge configuration.
    if !radio::ar2413_set_channel_2g(io,2407+5*u16::from(req.channel)){return Err(Error::Transport);}
    if !transport::ar2413_init_tx_q0(io){return Err(Error::Transport);}
    transport::ar2413_clear_keycache(io);
    transport::ar2413_set_sta_bssid(io,&sta,&req.bssid,0);
    initialize_rx(region,|o,v|io.dma_write(o,v));
    if !engine::start_rx(io,region.physical){return Err(Error::Transport);}
    let mut t=Transport{io,region,sta,ap:req.bssid,rx_index:0};
    let connected=connection::connect(&mut t,sta,req.bssid,&req.ssid[..usize::from(req.ssid_len)],&req.passphrase[..usize::from(req.pass_len)],snonce)?;
    Ok(Link{channel:req.channel,connected,sta,ap:req.bssid,rx_index:t.rx_index,pn:1})
}
impl Link{
    pub fn send(&mut self,io:&mut impl TransportIo,region:Region,eth:&[u8])->bool{
        if !(14..=1514).contains(&eth.len())||eth[6..12]!=self.sta{return false;}
        let mut frame=[0u8;1600];
        let Some(n)=ferric_ath5k::packet::encap_and_protect_eth(&mut frame,eth,&self.ap,&self.sta,true,&self.connected.tk,&mut self.connected.sequence,&mut self.pn)else{return false;};
        let mut t=Transport{io,region,sta:self.sta,ap:self.ap,rx_index:self.rx_index};
        t.transmit(&frame[..n],0x0d)
    }
    pub fn receive(&mut self,io:&mut impl TransportIo,region:Region,out:&mut [u8])->Result<Option<usize>,Error>{
        let mut raw=[0u8;1600];let mut t=Transport{io,region,sta:self.sta,ap:self.ap,rx_index:self.rx_index};
        let result=t.receive_raw(&mut raw,1);self.rx_index=t.rx_index;
        let Some(n)=result?else{return Ok(None);};
        match ferric_ath5k::packet::receive_eth(out,&raw[..n],&self.sta,&self.ap,true){
            Some((ferric_ath5k::packet::RxEthAction::Deliver,n))=>Ok(Some(n)),
            Some((ferric_ath5k::packet::RxEthAction::Eapol,n))=>{
                let mut reply=[0u8;256];
                let mut group=self.sta;group[0]|=1;
                let step=connection::group_rekey(&mut self.connected,&out[14..n],&mut reply,|key,index|{
                    transport::install_group_checked(io,index,key,&group)
                })?;
                if let connection::Rekey::Reply(n)=step{
                    let mut eth=[0u8;270];eth[..6].copy_from_slice(&self.ap);
                    eth[6..12].copy_from_slice(&self.sta);eth[12..14].copy_from_slice(&[0x88,0x8e]);
                    eth[14..14+n].copy_from_slice(&reply[..n]);
                    // Encrypt each retry with a fresh PN. Never reuse a nonce.
                    let mut ack=false;
                    for _ in 0..3{if self.send(io,region,&eth[..14+n]){ack=true;break;}}
                    if !ack{return Err(Error::Transport);}
                }
                Ok(None)
            },
            _=>Ok(None)
        }
    }
}

/// Non-secret reconnect coordinates only. No prior keys, nonce or PN.
pub struct PausePoint {
    pub region: Region,
    pub bssid: [u8;6],
    pub channel: u8,
    pub rx_index: usize,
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
    fn parked_status_requires_the_original_lease() {
        let region = Region::new(0x20000,0x40000).unwrap();
        let other = Region::new(0x24000,0x44000).unwrap();
        let p = Pause::Parked(PausePoint{region,bssid:[2;6],channel:6,rx_index:7});
        assert_eq!(p.status(Some(region)),0);
        assert_eq!(p.status(None),7);
        assert_eq!(p.status(Some(other)),7);
        assert_eq!(Pause::None.status(None),0);
        assert_eq!(Pause::None.status(Some(region)),7);
        assert_eq!(Pause::Fault.status(Some(region)),7);
    }
}
