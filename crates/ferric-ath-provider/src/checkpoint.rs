//! Fixed VGA progress marker for the separately built retained bench only.
//! A camera can preserve the last visible marker if a reset clears the screen.
//! No DOS/BIOS calls, DMA memory, user data, serial, or disk writes.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Stage {
    Enter = b'A',
    #[cfg(feature = "retained-bench")]
    MasterCall = b'B',
    #[cfg(feature = "retained-bench")]
    MasterReturned = b'C',
    RxCall = b'D',
    RxReturned = b'E',
    SessionReturned = b'F',
    Cleanup = b'G',
    DosReturn = b'H',
}

#[cfg(feature = "connect-checkpoints")]
const fn text_page(mode: u8, columns: u16, offset: u16, page: u8) -> bool {
    mode == 3 && columns == 80 && offset == 0 && page == 0
}

pub(crate) fn eligible() -> bool {
    #[cfg(all(target_arch = "x86", feature = "connect-checkpoints"))]
    {
        use core::ptr::read_volatile;
        // Fixed BIOS data-area cells; only the active color text page is supported.
        unsafe {
            text_page(read_volatile(0x449 as *const u8), read_volatile(0x44a as *const u16),
                      read_volatile(0x44e as *const u16), read_volatile(0x462 as *const u8))
        }
    }
    #[cfg(not(all(target_arch = "x86", feature = "connect-checkpoints")))]
    { true }
}

#[cfg(feature = "connect-checkpoints")]
const fn cell(ch: u8) -> u16 { 0x7000 | ch as u16 }

#[inline(always)]
pub(crate) fn mark(stage: Stage) {
    #[cfg(all(target_arch = "x86", feature = "connect-checkpoints"))]
    if eligible() {
        // First row, last four cells. Write the phase last; BIOS cursor state is unchanged.
        let dst = (0xb8000 + 76 * 2) as *mut u16;
        unsafe {
            core::ptr::write_volatile(dst, cell(b'A'));
            core::ptr::write_volatile(dst.add(1), cell(b'T'));
            core::ptr::write_volatile(dst.add(2), cell(b':'));
            core::ptr::write_volatile(dst.add(3), cell(stage as u8));
        }
    }
    let _ = stage;
}

#[cfg(all(test, feature = "connect-checkpoints"))]
mod tests {
    use super::*;
    #[test]
    fn checkpoint_console_requires_color_text_page_zero() {
        assert!(text_page(3, 80, 0, 0));
        for (m,c,o,p) in [(7,80,0,0),(3,40,0,0),(3,80,0x1000,0),(3,80,0,1)] {
            assert!(!text_page(m,c,o,p));
        }
    }
    #[test]
    fn phases_have_distinct_fixed_markers() {
        assert_eq!([Stage::Enter, Stage::MasterCall, Stage::MasterReturned,
                    Stage::RxCall, Stage::RxReturned, Stage::SessionReturned,
                    Stage::Cleanup, Stage::DosReturn].map(|stage| cell(stage as u8)),
                   [0x7041, 0x7042, 0x7043, 0x7044, 0x7045, 0x7046, 0x7047, 0x7048]);
    }
}
