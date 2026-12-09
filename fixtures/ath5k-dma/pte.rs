//! Exact Jemm v5.87 system-page reservation checks. No page-table I/O here.

pub const PAGE_MAP: u32 = 0xff80_0000;
const SYSTEM_START: u32 = 0xf840_0000;
const STOCK_RESERVED: u32 = 0x206;
const USER: u32 = 0x004;

/// Restrict recursive-PTE operations to the pinned PR_SYSTEM region and one
/// aligned 4 KiB page. The caller must have just reserved it.
pub fn system_slot(linear: u32) -> Option<u32> {
    if (SYSTEM_START..PAGE_MAP).contains(&linear) && linear & 0xfff == 0 {
        Some(PAGE_MAP + (linear >> 10))
    } else {
        None
    }
}

/// Accept only the stock, non-present, frame-less one-page reservation.
/// Preserve every bit except USER; refuse present/mapped/dirty/unknown slots.
pub fn tighten_reserved(raw: u32) -> Option<u32> {
    (raw == STOCK_RESERVED).then_some(raw & !USER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_stock_non_present_seed() {
        assert_eq!(tighten_reserved(0x206), Some(0x202));
        for bit in 0..32 {
            assert_eq!(tighten_reserved(0x206 ^ (1 << bit)), None, "bit {bit}");
        }
        for raw in [0, 0x603, 0x607, 0x1234_0607] {
            assert_eq!(tighten_reserved(raw), None);
        }
    }

    #[test]
    fn only_the_system_region_can_select_a_slot() {
        assert_eq!(system_slot(SYSTEM_START), Some(0xffbe_1000));
        assert_eq!(system_slot(PAGE_MAP - 0x1000), Some(0xffbf_dffc));
        for linear in [0, SYSTEM_START - 0x1000, SYSTEM_START + 1, PAGE_MAP, u32::MAX] {
            assert_eq!(system_slot(linear), None);
        }
    }
}
