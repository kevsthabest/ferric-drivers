//! Read-only check of an arena inside this exact JLM image. This is not the
//! active DMA allocator and never accepts a caller-supplied address.
use ferric_ath5k::dma::{Region, WIFI_DMA_SIZE};

const PAGE: u32 = 4096;
const START: u32 = 0xf840_0000;
const END: u32 = 0xff80_0000;
#[cfg(not(test))]
const PINNED_VMM: u32 = 0x0057_0005;

#[cfg(not(test))]
unsafe extern "C" {
    fn ath_arena_bounds(start: *mut u32, end: *mut u32);
    fn ath_vmm_version() -> u32;
    fn ath_owned_pte(linear: u32) -> u32;
}

#[derive(Debug, Eq, PartialEq)]
enum Refusal {
    Bounds = 2,
    Mapping = 3,
    Fragmented = 4,
    Unstable = 5,
}

fn candidate(start: u32, end: u32, mut pte: impl FnMut(u32) -> u32) -> Result<Region,Refusal> {
    let linear = start.checked_add(PAGE - 1).ok_or(Refusal::Bounds)? & !(PAGE - 1);
    if start < START || end > END || end <= start
        || linear.checked_add(WIFI_DMA_SIZE as u32).is_none_or(|last|last > end) {
        return Err(Refusal::Bounds);
    }

    let mut physical = [0u32; WIFI_DMA_SIZE / PAGE as usize];
    let check = |entry: u32| {
        let phys = entry & !(PAGE - 1);
        // Require present, writable supervisor pages; no physical page zero.
        // JLOAD's pointer guard uses MAX for an unreadable/unsupported entry.
        if entry == u32::MAX || entry & 7 != 3 || phys == 0 {
            Err(Refusal::Mapping)
        } else {
            Ok(phys)
        }
    };
    for (i, frame) in physical.iter_mut().enumerate() {
        *frame=check(pte(linear+i as u32*PAGE))?;
    }
    for (i, &frame) in physical.iter().enumerate() {
        if physical[0].checked_add(i as u32*PAGE)!=Some(frame) {
            return Err(Refusal::Fragmented);
        }
    }
    // Compare frame and required attributes, not incidental accessed/dirty bits.
    for (i, &frame) in physical.iter().enumerate() {
        if check(pte(linear+i as u32*PAGE))!=Ok(frame) {
            return Err(Refusal::Unstable);
        }
    }
    Region::new(linear,physical[0]).ok_or(Refusal::Bounds)
}

#[cfg(not(test))]
fn owned_candidate()->Result<Region,u32>{
    let (mut start,mut end)=(0,0);
    unsafe{ath_arena_bounds(&mut start,&mut end)};
    if unsafe{ath_vmm_version()}!=PINNED_VMM{return Err(1);}
    candidate(start,end,|linear|unsafe{ath_owned_pte(linear)}).map_err(|error|error as u32)
}
#[cfg(not(test))]
pub fn owned_region()->Option<Region>{owned_candidate().ok()}
#[cfg(test)]
pub fn owned_region()->Option<Region>{None}

#[cfg(not(test))]
#[unsafe(no_mangle)]
pub extern "C" fn ath_arena_check()->u32{
    match owned_candidate(){Ok(_)=>0,Err(code)=>code}
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: u32 = START + 0x1000;
    const PHYS: u32 = 0x0040_0000;
    const LIMIT: u32 = BASE + WIFI_DMA_SIZE as u32;

    #[test]
    fn aligns_to_interior_of_fixed_bounds_and_verifies_twice(){
        let mut reads=0;
        let a=candidate(BASE-15,LIMIT,|page|{
            assert_eq!(page,BASE+(reads%4)*PAGE);
            reads+=1;
            (PHYS+page-BASE)|3|if reads>4{0x60}else{0}
        }).unwrap();
        assert_eq!((a.linear,a.physical,reads),(BASE,PHYS,8));
    }

    #[test]
    fn refuses_outside_short_and_wrapped_bounds_before_reading(){
        for (start,end) in [(START-1,LIMIT),(BASE,LIMIT-1),(BASE,END+1),(u32::MAX-1,END)]{
            assert_eq!(candidate(start,end,|_|panic!("read outside arena")),Err(Refusal::Bounds));
        }
    }

    #[test]
    fn refuses_missing_user_and_read_only_pages(){
        for pte in [0,PHYS|1,PHYS|7,3,u32::MAX] {
            assert_eq!(candidate(BASE,LIMIT,|_|pte),Err(Refusal::Mapping));
        }
    }

    #[test]
    fn refuses_non_contiguous_duplicate_and_changed_pages(){
        for other in [0, 2*PAGE] {
            assert_eq!(candidate(BASE,LIMIT,|page|if page==BASE+PAGE{
                (PHYS+other)|3
            }else{(PHYS+page-BASE)|3}),Err(Refusal::Fragmented));
        }
        let mut reads=0;
        assert_eq!(candidate(BASE,LIMIT,|page|{
            reads+=1;
            (PHYS+page-BASE+if reads==6{4*PAGE}else{0})|3
        }),Err(Refusal::Unstable));
    }
}
