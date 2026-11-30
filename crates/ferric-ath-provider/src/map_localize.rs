//! C4.9 fixed-address read-only localization. No arbitrary mapping API.
//! Record physical targets and mapping outcomes, never export ring-0 pointers.
use ferric_ath5k::registers::RegisterIo;
use crate::{ath_map,ath_unmap,registers::Mmio};
const ROOT:u32=0xf7ebf000;
const SOCKET:u32=0xf7e00000;
const CHILD:u32=0xf7d00000;
pub(crate) const WORDS:usize=24;
pub(crate) trait Io{
    fn cfg(&mut self,b:u8,d:u8,f:u8,o:u8)->u32;
    fn map(&mut self,p:u32,n:u32)->u32;
    fn read(&mut self,l:u32,o:usize)->u32;
    fn free(&mut self,l:u32)->bool;
}
pub(crate) struct Platform;
impl Io for Platform{
    fn cfg(&mut self,b:u8,d:u8,f:u8,o:u8)->u32{unsafe{ferric_hw::pci::read32(b,d,f,o)}}
    fn map(&mut self,p:u32,n:u32)->u32{unsafe{ath_map(p,n)}}
    fn read(&mut self,l:u32,o:usize)->u32{Mmio(l).read(o)}
    fn free(&mut self,l:u32)->bool{unsafe{ath_unmap(l)!=0}}
}
fn status(io:&mut impl Io)->[u32;4]{
    [io.cfg(0,0,0,4),io.cfg(0,17,0,4),io.cfg(0,17,0,0x14),io.cfg(2,0,0,4)]
}
fn mapped(io:&mut impl Io,hold:&mut u32,p:u32,n:u32,o:usize)->Result<u32,u32>{
    *hold=io.map(p,n);
    if *hold==0{return Err(6);}
    let v=io.read(*hold,o);
    if !io.free(*hold){return Err(7);}
    *hold=0;Ok(v)
}
pub(crate) fn run(io:&mut impl Io,hold:&mut u32,socket:u32)->[u32;WORDS]{
    let mut r=[u32::MAX;WORDS];
    r[0]=1;r[1]=5;r[2]=ROOT;r[3]=SOCKET;r[4]=CHILD;
    if socket==0||*hold!=0{return r;}
    // Exact machine, existing owned socket, memory-only child and bridge.
    if io.cfg(0,0,0,0)!=0x164410b9||io.cfg(0,17,0,0)!=0x06171179||
       io.cfg(0,17,0,8)!=0x06070032||io.cfg(0,17,0,4)&0xffff!=2||
       io.cfg(0,17,0,0x10)!=SOCKET||io.cfg(0,17,0,0x18)&0xffffff!=0x020200||
       io.cfg(0,17,0,0x1c)!=CHILD||io.cfg(0,17,0,0x20)!=0xf7dff000||
       io.cfg(2,0,0,0)!=0x001a168c||io.cfg(2,0,0,4)&0xffff!=2||
       io.cfg(2,0,0,0x10)!=CHILD||io.cfg(2,0,0,0x48)&3!=0||
       io.cfg(0,12,0,0)!=0x00351033||io.cfg(0,12,0,4)&0xffff!=6||
       io.cfg(0,12,0,8)!=0x0c031041||io.cfg(0,12,0,0x10)!=ROOT||
       io.cfg(0,12,0,0x34)&0xff!=0x40||io.cfg(0,12,0,0x40)&0xff!=1||
       io.cfg(0,12,0,0x44)&3!=0{return r;}
    r[5]=io.read(socket,8);r[6]=io.read(socket,0x10);
    let decoded=ferric_cardbus::decode_socket_state(r[5]);
    if r[5]==u32::MAX||r[6]!=0x30||!decoded.card_present||!decoded.is_cardbus||!decoded.supports_3v3{return r;}
    macro_rules! sample{($index:expr,$p:expr,$n:expr,$o:expr)=>{
        match mapped(io,hold,$p,$n,$o){Ok(v)=>r[$index]=v,Err(e)=>{r[1]=e;return r;}}
    }}
    sample!(7,ROOT,1,0);
    sample!(8,SOCKET,1,8);
    sample!(9,SOCKET,1,0x10);
    // Keep the 16-page child mapping live across the independent-page test
    // only if needed in future; this first slice isolates sequential mapping.
    *hold=io.map(CHILD,16);
    if *hold==0{r[1]=6;return r;}
    r[12..16].copy_from_slice(&status(io));
    r[10]=io.read(*hold,0x4020);
    r[16..20].copy_from_slice(&status(io));
    if !io.free(*hold){r[1]=7;return r;}
    *hold=0;
    sample!(11,CHILD+0x4000,1,0x20);
    r[20..24].copy_from_slice(&status(io));
    r[1]=0;r
}
#[cfg(test)]
mod tests{
 use super::*;
 struct Mock{maps:std::vec::Vec<(u32,u32)>,reads:std::vec::Vec<(u32,usize)>,free:bool,wrong:bool}
 impl Io for Mock{
  fn cfg(&mut self,b:u8,d:u8,_:u8,o:u8)->u32{match(b,d,o){
   (0,0,0)=>0x164410b9,(0,17,0)=>0x06171179,(0,17,8)=>0x06070032,
   (0,17,4)|(2,0,4)=>2,(0,17,0x10)=>SOCKET,(0,17,0x18)=>0x20200,
   (0,17,0x1c)=>CHILD,(0,17,0x20)=>0xf7dff000,(2,0,0)=>0x001a168c,
   (2,0,0x10)=>if self.wrong{0}else{CHILD},(2,0,0x48)=>0,
   (0,12,0)=>0x00351033,(0,12,4)=>6,(0,12,8)=>0x0c031041,
   (0,12,0x10)=>ROOT,(0,12,0x34)=>0x40,(0,12,0x40)=>1,(0,12,0x44)=>0,_=>0}}
  fn map(&mut self,p:u32,n:u32)->u32{self.maps.push((p,n));p}
  fn read(&mut self,l:u32,o:usize)->u32{self.reads.push((l,o));if l==ROOT{0x10}else if l==SOCKET{if o==8{0x30000820}else{0x30}}else{u32::MAX}}
  fn free(&mut self,_:u32)->bool{self.free}
 }
 fn mock()->Mock{Mock{maps:std::vec::Vec::new(),reads:std::vec::Vec::new(),free:true,wrong:false}}
 #[test]fn fixed_targets_and_unreadable_child(){let mut m=mock();let mut l=0;let r=run(&mut m,&mut l,SOCKET);assert_eq!(r[1],0);assert_eq!(r[7],0x10);assert_eq!(r[8],r[5]);assert_eq!(r[10],u32::MAX);assert_eq!(m.maps,[(ROOT,1),(SOCKET,1),(SOCKET,1),(CHILD,16),(CHILD+0x4000,1)]);assert_eq!(l,0);}
 #[test]fn wrong_bar_refused(){let mut m=mock();m.wrong=true;let mut l=0;assert_eq!(run(&mut m,&mut l,SOCKET)[1],5);assert!(m.maps.is_empty());}
 #[test]fn failed_free_retains_and_stops(){let mut m=mock();m.free=false;let mut l=0;assert_eq!(run(&mut m,&mut l,SOCKET)[1],7);assert_eq!(l,ROOT);assert_eq!(m.maps.len(),1);assert_eq!(run(&mut m,&mut l,SOCKET)[1],5);}
}
