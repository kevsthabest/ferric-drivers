//! One-shot memory-only rehearsal. Not part of the shipping driver workspace.
#![no_std]

use ath5k_dma_fixture::rehearsal::target::Rehearsal;
use core::{fmt, ptr};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop { core::hint::spin_loop(); }
}

/// # Safety
/// The pinned test boot and verified owner receipt must establish exclusive
/// ownership of `physical`. Called from the serialized JLM dispatch only.
/// `out` must designate 24 writable bytes in the checked DOS caller buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rehearsal_run(physical: u32, out: *mut u32) -> u32 {
    let resident = match unsafe { Rehearsal::prepare(physical) } {
        Ok(r) => r,
        Err(e) => return unsafe { rehearsal_error(e, out) },
    };
    let (snapshot, observations) = match unsafe { resident.observed_readback() } {
        Ok(values) => values,
        Err(e) => return unsafe { rehearsal_error(e, out) },
    };
    // Materialize the diagnostic as an extra consistency check, separately
    // from the binary mapping observations. Nothing writes to DOS here.
    let mut count = 0usize;
    struct Count<'a>(&'a mut usize);
    impl fmt::Write for Count<'_> {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            *self.0 += s.len();
            Ok(())
        }
    }
    if snapshot.write_diagnostic(Count(&mut count)).is_err() || count == 0 {
        return 8;
    }
    for (i, obs) in observations.into_iter().enumerate() {
        unsafe {
            ptr::write_unaligned(out.add(i * 3), obs.linear);
            ptr::write_unaligned(out.add(i * 3 + 1), obs.pte);
            ptr::write_unaligned(out.add(i * 3 + 2), obs.translated);
        }
    }
    // No Drop path releases either the VMM mapping or VCPI allocation.
    0
}

unsafe fn rehearsal_error(e: ath5k_dma_fixture::rehearsal::target::Error, out: *mut u32) -> u32 {
    use ath5k_dma_fixture::jemm_page::Error as Page;
    use ath5k_dma_fixture::rehearsal::target::Error;
    match e {
        Error::Page(Page::AlreadyAttempted) => 3,
        Error::Page(Page::Reserve) => 4,
        Error::Page(Page::Commit) => 5,
        Error::Page(Page::Binding(raw_pte)) => {
            // Only a PTE observation, NOT a success snapshot. The mapped
            // physical frame was not touched if this was the entry check.
            unsafe { ptr::write_unaligned(out, raw_pte) };
            6
        },
        Error::Page(Page::Translation) => 7,
        Error::Page(_) | Error::Snapshot(_) => 8,
    }
}
