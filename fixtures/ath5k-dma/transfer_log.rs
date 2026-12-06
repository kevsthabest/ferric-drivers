//! Offline policy for the transfer fixture's exclusive scratch log.
//! Implementations must use the fixed scratch file, never an arbitrary path.

use super::transfer::{CHECKPOINT_SIZE, Fault, Stage};

/// Single-use file operations; the backend must bound each DOS call.
/// There is intentionally no truncate, seek, reopen, delete or retry.
pub trait LogIo {
    fn create_new_log(&mut self) -> Result<(), Fault>;
    fn write_log_record(&mut self, bytes: &[u8; CHECKPOINT_SIZE]) -> Result<usize, Fault>;
    fn commit_log_record(&mut self) -> Result<(), Fault>;
    fn close_log(&mut self) -> Result<(), Fault>;
}

pub(crate) struct TransferLog {
    next: u8,
    failed: bool,
}

impl TransferLog {
    pub(crate) const fn new() -> Self {
        Self {
            next: 1,
            failed: false,
        }
    }

    /// No I/O after a fault, even via another call. Partial evidence may
    /// remain; an explicit successful terminal result is also required.
    pub(crate) fn append(
        &mut self,
        io: &mut impl LogIo,
        bytes: &[u8; CHECKPOINT_SIZE],
    ) -> Result<(), Fault> {
        if self.failed {
            return Err(Fault::Refused);
        }
        self.failed = true;
        if self.next > Stage::StopObservedPendingRecovery as u8
            || &bytes[..4] != b"FDC1"
            || bytes[4] != self.next
            || bytes[5] != self.next
        {
            return Err(Fault::Refused);
        }
        if self.next == Stage::Authorized as u8 {
            io.create_new_log()?;
        }
        if io.write_log_record(bytes)? != bytes.len() {
            return Err(Fault::Platform);
        }
        io.commit_log_record()?;
        if self.next == Stage::StopObservedPendingRecovery as u8 {
            io.close_log()?;
        }
        self.next += 1;
        self.failed = false;
        Ok(())
    }
}
