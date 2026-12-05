#![no_std]

//! Host-only specification model for the disposable DOS reservation stage.
//! The actual 16-bit .COM uses Jemm’s public V86 interrupt, not this model.
use core::fmt::{self, Write};

const PAGE: u32 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidBoot,
    Attempted,
    Allocation(u8),
    InvalidFrame,
}

#[cfg(test)]
struct OneShot(bool);

#[derive(Debug, Eq, PartialEq)]
pub struct Reservation {
    boot: [u8; 16],
    frame: u32,
}

#[cfg(test)]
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
