#![no_std]

//! Independent test-boot owner. No fixture dependency, mapping, deallocation,
//! JLM entry point, or hardware access. Only the trusted loader may provide
//! the boot identity and VCPI allocator binding.
use core::fmt::{self, Write};

const PAGE: u32 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidBoot,
    Attempted,
    Allocation(u8),
    InvalidFrame,
}

#[cfg(any(test, all(feature = "jemm-owner", target_arch = "x86", target_os = "none")))]
struct OneShot(bool);

#[derive(Debug, Eq, PartialEq)]
pub struct Reservation {
    boot: [u8; 16],
    frame: u32,
}

#[cfg(any(test, all(feature = "jemm-owner", target_arch = "x86", target_os = "none")))]
impl OneShot {
    fn reserve(&mut self, boot: [u8; 16], allocate: impl FnOnce() -> Result<u32, u8>)
        -> Result<Reservation, Error>
    {
        if self.0 {
            return Err(Error::Attempted);
        }
        if boot == [0; 16] {
            return Err(Error::InvalidBoot);
        }
        // Consume the attempt before any allocator call; even an ambiguous
        // result cannot be retried or treated as a valid reservation.
        self.0 = true;
        let frame = allocate().map_err(Error::Allocation)?;
        if frame < PAGE || frame % PAGE != 0 || frame.checked_add(PAGE - 1).is_none() {
            return Err(Error::InvalidFrame);
        }
        Ok(Reservation { boot, frame })
    }
}

impl Reservation {
    /// Data for the coordinator, collected separately from fixture output.
    /// Formatting alone does not authenticate it or flush it to storage.
    pub fn write_record(&self, mut sink: impl Write) -> fmt::Result {
        write!(sink, "{{\"boot_id\":\"")?;
        for byte in self.boot {
            write!(sink, "{byte:02x}")?;
        }
        writeln!(sink, "\",\"base\":{},\"size\":{PAGE}}}", self.frame)
    }
}

#[cfg(all(feature = "jemm-owner", target_arch = "x86", target_os = "none"))]
pub mod jemm {
    use super::*;
    use core::{cell::UnsafeCell, ptr::NonNull};

    struct Serialized(UnsafeCell<OneShot>);
    // The trusted loader serializes entry and forbids interrupts/unload.
    unsafe impl Sync for Serialized {}
    static OWNER: Serialized = Serialized(UnsafeCell::new(OneShot(false)));

    /// Retain the page in JemmEx's VCPI pool for this boot. No release is
    /// issued even if the output record is lost or cannot be written.
    ///
    /// # Safety
    /// Run once under a trusted non-unloadable ring-0 owner in a disposable
    /// Jemm v5.87 boot, before the fixture. Serialize entry outside IRQs.
    /// The loader must establish DS/ES/SS flat and matching Jemm context and
    /// supply the validated near-code pointer from slot 4 of Jemm's VCPI
    /// table, never from an order, report, command line or hardcoded address.
    /// The per-boot identity must originate with the coordinator. No driver or
    /// other authority may free the allocation before the boot ends.
    pub unsafe fn reserve_boot_page(boot: [u8; 16], de04_entry: NonNull<()>)
        -> Result<Reservation, Error>
    {
        unsafe { (&mut *OWNER.0.get()).reserve(boot, || allocate(de04_entry)) }
    }

    unsafe fn allocate(entry: NonNull<()>) -> Result<u32, u8> {
        let status: u32;
        let frame: u32;
        // Match JLOAD AllocPage: this is a near call into its VCPI table,
        // not a V86 interrupt in protected mode. AH is the service status.
        unsafe {
            core::arch::asm!(
                "push ebx",
                "push esi",
                "push edi",
                "push ebp",
                "cld",
                "call {entry:e}",
                "cld",
                "pop ebp",
                "pop edi",
                "pop esi",
                "pop ebx",
                entry = in(reg) entry.as_ptr(),
                lateout("eax") status,
                lateout("edx") frame,
                clobber_abi("C"),
            );
        }
        let ah = (status >> 8) as u8;
        if ah == 0 { Ok(frame) } else { Err(ah) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;

    #[test]
    fn valid_frame_emits_one_record_even_at_top_of_address_space() {
        let mut owner = OneShot(false);
        let r = owner.reserve([0xa5; 16], || Ok(0xffff_f000)).unwrap();
        let mut record = String::new();
        r.write_record(&mut record).unwrap();
        assert_eq!(record, "{\"boot_id\":\"a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5\",\"base\":4294963200,\"size\":4096}\n");
        assert_eq!(owner.reserve([0xa5; 16], || panic!("second call")), Err(Error::Attempted));
    }

    #[test]
    fn invalid_boot_is_rejected_before_calling_allocator() {
        let mut owner = OneShot(false);
        assert_eq!(owner.reserve([0; 16], || panic!("invalid boot")), Err(Error::InvalidBoot));
        assert!(owner.reserve([1; 16], || Ok(PAGE)).is_ok());
    }

    #[test]
    fn failed_or_ambiguous_allocation_cannot_be_retried() {
        for frame in [Err(0x84), Ok(0), Ok(0x1001)] {
            let mut owner = OneShot(false);
            assert!(owner.reserve([1; 16], || frame).is_err());
            assert_eq!(owner.reserve([1; 16], || panic!("retry")), Err(Error::Attempted));
        }
    }
}
