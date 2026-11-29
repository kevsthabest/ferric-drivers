//! DynaBook SS2000M BIOS 1.20 resource profile for a narrow slot-zero test.
//! DOS PCIEVID.TXT + Linux RESMAP.TXT (2026-11-28) + matching DSDT.
//! Not a general PCI allocator; other firmware or resource layouts are refused.
use crate::audit::PciRead;
use crate::resources::Range;
pub const AGP:Range=Range{base:0xf0000000,len:0x04000000};
pub const GRAPHICS:Range=Range{base:0xf7f00000,len:0x06100000};
/// PCI0._CRS static memory descriptors, DSDT offsets 0x7b7/0x7d1/0x7eb.
/// BIOS 1.20 live DSDT checksum valid and identical to high-ROM copy.
/// Translation offsets zero. These producer windows describe containment,
/// NOT the dynamic motherboard exclusions returned by MEM._CRS.
pub const ROOT_WINDOWS:[Range;3]=[
 Range{base:0x000a0000,len:0x20000},
 Range{base:0x000d8000,len:0x8000},
 Range{base:0x40100000,len:0xbeda0000},
];
/// Evaluated PNP0C01 memory declarations from Linux RESMAP.TXT (inclusive).
/// Include even regions Linux could not insert because of existing reservations.
pub const MOTHERBOARD_RESERVATIONS:[(u32,u32);7]=[
 (0,0x0009ffff),(0x000e0000,0x000effff),(0x000f0000,0x000fffff),
 (0x00100000,0x0efeffff),(0x0eff0000,0x0effffff),
 (0x0f000000,0x0fffffff),(0xffe00000,0xffffffff),
];
/// Linux measured these BAR sizes at the same bases as the DOS boot capture.
/// Only high-root allocations are considered; all low reservations are thereby
/// excluded, including VGA/ROM ranges not represented by PNP0C01.
pub const KNOWN_OCCUPIED:[Range;10]=[
 AGP,GRAPHICS,
 Range{base:0xf7eff000,len:0x1000},
 Range{base:0xf7efe000,len:0x1000},
 Range{base:0xf7ec0000,len:0x20000},
 Range{base:0xf7ebf000,len:0x1000},
 Range{base:0xf7ebe000,len:0x1000},
 Range{base:0xf7ebdf00,len:0x100},
 Range{base:0xf7ebdc00,len:0x200},
 Range{base:0xffe00000,len:0x200000},
];
/// Restrict authorization to the high PCI0._CRS window. Linux used a
/// different E820 allocator, so its CardBus assignments are NOT reused.
const HIGH_ROOT:[Range;1]=[ROOT_WINDOWS[2]];
/// Complete for the fixed slot-zero candidate and captured cold-boot
/// resource layout, not a blanket claim about arbitrary PCI allocation.
/// The runtime caller must also match the full configuration fingerprint.
pub const EVIDENCE:crate::authorization::Evidence<'static>=crate::authorization::Evidence{
 root_windows:&HIGH_ROOT,occupied:&KNOWN_OCCUPIED,occupied_buses:&[1,3,4],complete:true,
};
/// Maximum naturally aligned size of an assigned conventional memory BAR.
/// This is an upper bound, NOT measured size, and assumes compliant decoding.
/// Zero, I/O, reserved and 64-bit BAR encodings are deliberately rejected.
pub const fn upper_bound(raw:u32)->Option<Range>{
 if raw==u32::MAX||raw&7!=0{return None;}
 let base=raw&!15;
 if base==0{return None;}
 Some(Range{base,len:base&base.wrapping_neg()})
}
/// The capture's non-graphics endpoint memory BARs; graphics is already
/// covered by the full AGP bridge window. Do not use these as root windows.
pub const ENDPOINT_BARS:[u32;7]=[0xf7eff000,0xf7efe000,0xf7ec0000,0xf7ebf000,0xf7ebe000,0xf7ebdf00,0xf7ebdc00];
pub fn endpoint_bounds_clear(r:crate::SlotResources)->bool{
 let Ok(ranges)=crate::resources::validate(r,&[AGP,GRAPHICS],&[])else{return false;};
 ENDPOINT_BARS.iter().all(|&raw|upper_bound(raw).is_some_and(|b|ranges.iter().all(|r|!r.overlaps(b))))
}
// First 64 config bytes from the captured responding functions, with
// byte-identical audio and VGA aliases compressed into function masks.
struct Profile{bus:u8,dev:u8,functions:u8,config:[u32;16]}
const PROFILES:[Profile;14]=[
 Profile{bus:0,dev:0,functions:0x1,config:[0x164410b9,0xa2100007,0x06000001,0x00000000,0xf0000008,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x000000b0,0x00000000,0x00000000]},
 Profile{bus:0,dev:1,functions:0x1,config:[0x524710b9,0x04000007,0x06040000,0x00010000,0x00000000,0x00000000,0x00010100,0xa22000f0,0xfdf0f7f0,0x0000fff0,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00080000]},
 Profile{bus:0,dev:4,functions:0x1,config:[0x522910b9,0x02900005,0x0101e0c3,0x00004000,0x00000000,0x00000000,0x00000000,0x00000000,0x0000eff1,0x00000000,0x00000000,0x00041179,0x00000000,0x00000060,0x00000000,0x040201ff]},
 Profile{bus:0,dev:6,functions:0xff,config:[0x545110b9,0xc2900007,0x04010001,0x00004000,0x0000ed01,0xf7eff000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00041179,0x00000000,0x000000dc,0x00000000,0x1802010b]},
 Profile{bus:0,dev:7,functions:0x1,config:[0x153310b9,0x0210000f,0x06010000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00041179,0x00000000,0x000000a0,0x00000000,0x00000000]},
 Profile{bus:0,dev:8,functions:0x1,config:[0x710110b9,0x02000000,0x06800000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00011179,0x00000000,0x00000000,0x00000000,0x00000000]},
 Profile{bus:0,dev:10,functions:0x1,config:[0x12298086,0x02900007,0x0200000d,0x00004008,0xf7efe000,0x0000eb41,0xf7ec0000,0x00000000,0x00000000,0x00000000,0x00000000,0x00011179,0x00000000,0x000000dc,0x00000000,0x3808010b]},
 Profile{bus:0,dev:12,functions:0x1,config:[0x00351033,0x02100006,0x0c031041,0x00804008,0xf7ebf000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00031179,0x00000000,0x00000040,0x00000000,0x2a01010b]},
 Profile{bus:0,dev:12,functions:0x2,config:[0x00351033,0x02100006,0x0c031041,0x00004008,0xf7ebe000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00031179,0x00000000,0x00000040,0x00000000,0x2a01020b]},
 Profile{bus:0,dev:12,functions:0x4,config:[0x00e01033,0x02100006,0x0c032002,0x00004008,0xf7ebdf00,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00011179,0x00000000,0x00000040,0x00000000,0x2210030b]},
 Profile{bus:0,dev:17,functions:0x1,config:[0x06171179,0x04900007,0x06070032,0x00824000,0x00000000,0x04800080,0x00030300,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x000001ff]},
 Profile{bus:0,dev:17,functions:0x2,config:[0x06171179,0x04900007,0x06070032,0x00824000,0x00000000,0x04800080,0x00040400,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x000002ff]},
 Profile{bus:0,dev:18,functions:0x1,config:[0x08051179,0x02100002,0x08800003,0x00000000,0xf7ebdc00,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00000000,0x00011179,0x00000000,0x00000080,0x00000000,0x0000010b]},
 Profile{bus:1,dev:0,functions:0xff,config:[0x88201023,0x02300007,0x03000082,0x00000800,0xfc000000,0xfbc00000,0xf8000000,0xf7ff8000,0x00000000,0x00000000,0x00000000,0x00011179,0x00000000,0x00000080,0x00000000,0x0000010b]},
];
fn expected(b:u8,d:u8,f:u8)->Option<&'static Profile>{
 PROFILES.iter().find(|p|p.bus==b&&p.dev==d&&p.functions&(1u8<<f)!=0)
}
/// Match every function on every captured bus, including aliases, and
/// reject unexpected devices. Compare command, class, header type, BARs,
/// expansion ROM BARs and bridge routing; omit volatile PCI status fields.
pub fn matches_capture(io:&mut impl PciRead)->bool{
 for b in 0..=4 {for d in 0..32 {for f in 0..8 {
  let id=io.read(b,d,f,0);
  let Some(p)=expected(b,d,f) else {
   if id as u16!=0xffff&&id as u16!=0{return false;}continue;
  };
  if id!=p.config[0]||io.read(b,d,f,4)&0xffff!=p.config[1]&0xffff||
   io.read(b,d,f,8)!=p.config[2]||io.read(b,d,f,12)&0x00ff0000!=p.config[3]&0x00ff0000{return false;}
  let header=(p.config[3]>>16)&0x7f;
  let indices:&[usize]=match header{0=>&[4,5,6,7,8,9,12],1=>&[4,5,6,8,9,10,11,12,14],2=>&[4,6,7,8,9,10,11,12,13,14],_=>return false};
  for &i in indices{if io.read(b,d,f,(i*4) as u8)!=p.config[i]{return false;}}
  if header==1&&io.read(b,d,f,0x1c)&0xffff!=p.config[7]&0xffff{return false;}
  if header==2&&io.read(b,d,f,0x3c)&0xffff!=p.config[15]&0xffff{return false;}
 }}}
 // AGP aperture encoding and base are chipset-specific.
 io.read(0,0,0,0xbc)==8&&io.read(0,0,0,0xc4)==0xf0000000
}
/// Authorize only the exact fixed slot-zero proposal, not arbitrary free
/// space inside the high root window. Check all evaluated motherboard
/// reservations, including low memory, independently of the resource list.
pub fn authorize(r:crate::SlotResources)->bool{
 let Some(fixed)=crate::slot_resources(0)else{return false;};
 if r.bar0_phys!=fixed.bar0_phys||r.mem0_base!=fixed.mem0_base||
  r.mem0_limit!=fixed.mem0_limit||r.sec_bus!=fixed.sec_bus||r.irq_line!=fixed.irq_line{return false;}
 let Ok(ranges)=crate::resources::validate(r,EVIDENCE.occupied,EVIDENCE.occupied_buses)else{return false;};
 if MOTHERBOARD_RESERVATIONS.iter().any(|&(first,last)|ranges.iter().any(|x|
  u64::from(x.base)<=u64::from(last)&&u64::from(first)<u64::from(x.base)+u64::from(x.len))){return false;}
 endpoint_bounds_clear(r)&&crate::authorization::check(0,r,&EVIDENCE).is_ok()
}
#[cfg(test)]
mod tests{
 use super::*;
 struct Mock{change:bool,extra:bool,alias_change:bool}
 impl PciRead for Mock{fn read(&mut self,b:u8,d:u8,f:u8,o:u8)->u32{
  if self.change&&(b,d,f,o)==(0,10,0,0x18){return 0xf7d00000;}
  if self.extra&&(b,d,f,o)==(2,0,0,0){return 0x001a168c;}
  if self.alias_change&&(b,d,f,o)==(0,6,7,0x14){return 0xf7d00000;}
  if (b,d,f,o)==(0,0,0,0xbc){return 8;}
  if (b,d,f,o)==(0,0,0,0xc4){return 0xf0000000;}
  expected(b,d,f).and_then(|p|p.config.get(o as usize/4).copied()).unwrap_or(u32::MAX)
 }}
 #[test]fn fingerprint_rejects_relocation_and_unexpected_functions(){
  let mut m=Mock{change:false,extra:false,alias_change:false};
  assert!(matches_capture(&mut m));m.change=true;assert!(!matches_capture(&mut m));
  m.change=false;m.extra=true;assert!(!matches_capture(&mut m));
  m.extra=false;m.alias_change=true;assert!(!matches_capture(&mut m));
 }
 #[test]fn conservative_bar_bounds(){
  assert_eq!(upper_bound(0xf7ec0000),Some(Range{base:0xf7ec0000,len:0x40000}));
  assert_eq!(upper_bound(0xf7ebdf00).unwrap().len,256);
  assert_eq!(upper_bound(0xf7ebdc00).unwrap().len,1024);
  for raw in [0,1,4,0xffffffff,0xf7e00002]{assert!(upper_bound(raw).is_none());}
  let mut r=crate::slot_resources(0).unwrap();assert!(endpoint_bounds_clear(r));
  r.bar0_phys=0xf7ec1000;assert!(!endpoint_bounds_clear(r));
 }
 #[test]fn firmware_and_linux_evidence_authorizes_fixed_proposal_only(){
  use crate::authorization::{check,check_known,Error};
  assert_eq!(u64::from(ROOT_WINDOWS[2].base)+u64::from(ROOT_WINDOWS[2].len)-1,0xfee9ffff);
  for (i,&raw) in ENDPOINT_BARS.iter().enumerate(){
   let bound=upper_bound(raw).unwrap();let measured=KNOWN_OCCUPIED[i+2];
   assert_eq!(bound.base,measured.base);assert!(bound.len>=measured.len);
  }
  let mut r=crate::slot_resources(0).unwrap();
  assert_eq!(check(0,r,&EVIDENCE),Ok(()));assert!(authorize(r));
  r.bar0_phys=0x40000000;assert_eq!(check_known(0,r,&EVIDENCE),Err(Error::MissingWindow));
  r.bar0_phys=0xf7eff000;assert_eq!(check_known(0,r,&EVIDENCE),Err(Error::Occupied));
  r.bar0_phys=0xf7e01000;assert!(!authorize(r));
  assert!(!authorize(crate::slot_resources(1).unwrap()));
 }
 #[test]fn known_windows_disjoint(){
  assert_eq!(u64::from(GRAPHICS.base)+u64::from(GRAPHICS.len)-1,0xfdffffff);
  let r=crate::resources::validate(crate::slot_resources(0).unwrap(),&[AGP,GRAPHICS],&[]).unwrap();
  assert_eq!(r[1].len,0x100000);
 }
}
