//! Fixed read-only root PCI positive control; no BAR sizing or device writes.
use crate::{ath_map,ath_unmap,ath_ohci_cfg,registers::Mmio};
use ferric_ath5k::registers::RegisterIo;

const BAR:u32=0xf7ebf000;
pub(crate) trait Io{
    fn config(&mut self,offset:u32)->u32;
    fn map(&mut self)->u32;
    fn read_revision(&mut self,linear:u32)->u32;
    fn unmap(&mut self,linear:u32)->bool;
}
pub(crate) struct Platform;
impl Io for Platform{
    fn config(&mut self,offset:u32)->u32{unsafe{ath_ohci_cfg(offset)}}
    fn map(&mut self)->u32{unsafe{ath_map(BAR,1)}}
    fn read_revision(&mut self,linear:u32)->u32{Mmio(linear).read(0)}
    fn unmap(&mut self,linear:u32)->bool{unsafe{ath_unmap(linear)}!=0}
}
pub(crate) fn run(io:&mut impl Io,retained:&mut u32,child_active:bool)->[u32;8]{
    let mut r=[1,2,u32::MAX,u32::MAX,u32::MAX,u32::MAX,u32::MAX,u32::MAX];
    if child_active||*retained!=0{return r;}
    r[1]=5;
    r[2]=io.config(0);
    if r[2]!=0x00351033{return r;}
    r[3]=io.config(4);
    r[4]=io.config(8);
    r[5]=io.config(0x10);
    if r[3]&0xffff!=6||r[4]!=0x0c031041||r[5]!=BAR||
       r[3]&(1<<20)==0||io.config(0x34)&0xff!=0x40||
       io.config(0x40)&0xff!=1{return r;}
    r[6]=io.config(0x44);
    if r[6]==u32::MAX||r[6]&3!=0{return r;}
    r[1]=6;
    *retained=io.map();
    if *retained==0{return r;}
    r[7]=io.read_revision(*retained);
    r[1]=7;
    if !io.unmap(*retained){return r;}
    *retained=0;
    r[1]=if r[7]==0x10||r[7]==0x110{0}else{8};
    r
}
#[cfg(test)]
mod tests{
    use super::*;
    struct Mock{bar:u32,pm:u32,revision:u32,linear:u32,free:bool,events:std::vec::Vec<&'static str>}
    impl Mock{fn new()->Self{Self{bar:BAR,pm:0,revision:0x110,linear:0x81234000,free:true,events:std::vec::Vec::new()}}}
    impl Io for Mock{
        fn config(&mut self,o:u32)->u32{match o{0=>0x00351033,4=>0x02100006,8=>0x0c031041,0x10=>self.bar,0x34=>0x40,0x40=>0xfe420001,0x44=>self.pm,_=>panic!()}}
        fn map(&mut self)->u32{self.events.push("map");self.linear}
        fn read_revision(&mut self,l:u32)->u32{assert_eq!(l,self.linear);self.events.push("read");self.revision}
        fn unmap(&mut self,l:u32)->bool{assert_eq!(l,self.linear);self.events.push("unmap");self.free}
    }
    #[test]fn success(){let mut m=Mock::new();let mut l=0;assert_eq!(run(&mut m,&mut l,false)[1],0);assert_eq!(l,0);assert_eq!(m.events,["map","read","unmap"]);}
    #[test]fn changed_bar_or_d3(){for pm in [0,3]{let mut m=Mock::new();m.pm=pm;if pm==0{m.bar+=0x1000;}let mut l=0;assert_eq!(run(&mut m,&mut l,false)[1],5);assert!(m.events.is_empty());}}
    #[test]fn mapping_failed(){let mut m=Mock::new();m.linear=0;let mut l=0;assert_eq!(run(&mut m,&mut l,false)[1],6);assert_eq!(m.events,["map"]);}
    #[test]fn invalid_revision_freed(){let mut m=Mock::new();m.revision=u32::MAX;let mut l=0;assert_eq!(run(&mut m,&mut l,false)[1],8);assert_eq!(l,0);}
    #[test]fn failed_free_blocks_repeat(){let mut m=Mock::new();m.free=false;let mut l=0;assert_eq!(run(&mut m,&mut l,false)[1],7);assert_eq!(l,m.linear);assert_eq!(run(&mut m,&mut l,false)[1],2);assert_eq!(m.events.len(),3);}
    #[test]fn child_active_refused(){let mut m=Mock::new();let mut l=0;assert_eq!(run(&mut m,&mut l,true)[1],2);assert!(m.events.is_empty());}
}
