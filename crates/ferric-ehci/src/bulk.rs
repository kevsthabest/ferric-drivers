//! Descriptor planning for a single high-speed bulk OUT transfer. A record can
//! span multiple qTDs without becoming multiple USB requests. No queue
//! publication or completion handling is done here.

use crate::queue::{Pid, Qtd, qtd_token};

const PAGE: u32 = 4096;
const QTD_BYTES: u32 = 32;
pub const MAX_DESCRIPTORS: usize = 16;
pub const MAX_TRANSFER: usize = MAX_DESCRIPTORS * PAGE as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Length,
    Address,
}

#[derive(Debug)]
pub struct Chain {
    descriptors: [Qtd; MAX_DESCRIPTORS],
    used: usize,
}

impl Chain {
    pub fn descriptors(&self) -> &[Qtd] {
        &self.descriptors[..self.used]
    }
}

/// Build descriptors for a contiguous, provider-owned DMA buffer and qTD
/// array. Use an endpoint with max packet size 512 and data-toggle control
/// disabled in the QH, so the controller carries the toggle through the
/// chain. Set the starting toggle in the QH overlay before publication.
/// Terminal zero-length-packet policy is a device-protocol decision and
/// deliberately outside this helper.
pub fn high_speed_out(buffer: u32, first_qtd: u32, bytes: usize) -> Result<Chain, Error> {
    if bytes == 0 || bytes > MAX_TRANSFER {
        return Err(Error::Length);
    }
    let used = bytes.div_ceil(PAGE as usize);
    let valid_buffer = buffer != 0 && buffer & (PAGE - 1) == 0;
    let valid_qtd = first_qtd != 0 && first_qtd & (QTD_BYTES - 1) == 0;
    // set_buffer populates all five page pointers for each descriptor.
    let buffer_end = buffer.checked_add((used as u32 - 1 + 4) * PAGE);
    let qtd_end = first_qtd.checked_add(used as u32 * QTD_BYTES - 1);
    if !valid_buffer || !valid_qtd || buffer_end.is_none() || qtd_end.is_none() {
        return Err(Error::Address);
    }
    let buffer_last = buffer.checked_add(bytes as u32 - 1).ok_or(Error::Address)?;
    if first_qtd <= buffer_last && buffer <= qtd_end.ok_or(Error::Address)? {
        return Err(Error::Address);
    }

    let mut chain = Chain {
        descriptors: [Qtd::IDLE; MAX_DESCRIPTORS],
        used,
    };
    for (i, qtd) in chain.descriptors[..used].iter_mut().enumerate() {
        let last = i + 1 == used;
        let offset = i * PAGE as usize;
        let len = (bytes - offset).min(PAGE as usize);
        if !last {
            qtd.next = first_qtd + (i as u32 + 1) * QTD_BYTES;
        }
        qtd.token = qtd_token(Pid::Out, 3, last, len as u16, false);
        qtd.set_buffer(buffer + offset as u32);
    }
    Ok(chain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::LINK_TERMINATED;

    #[test]
    fn maximum_firmware_record_spans_thirteen_descriptors_in_one_chain() {
        let bytes = 48 * 1024 + 32;
        let chain = high_speed_out(0x10000, 0x90000, bytes).unwrap();
        let chain = chain.descriptors();
        assert_eq!(chain.len(), 13);
        let mut total = 0;
        for (i, q) in chain.iter().enumerate() {
            let last = i == 12;
            assert_eq!(q.pages[0], 0x10000 + i as u32 * PAGE);
            assert_eq!(q.alt_next, LINK_TERMINATED);
            let len = Qtd::bytes_remaining(q.token);
            assert_eq!(len, if last { 32 } else { 4096 });
            assert_eq!(
                q.next,
                if last {
                    LINK_TERMINATED
                } else {
                    0x90000 + (i as u32 + 1) * QTD_BYTES
                }
            );
            assert_eq!((q.token >> 15) & 1, u32::from(last));
            assert_eq!((q.token >> 8) & 3, Pid::Out as u32);
            total += usize::from(len);
        }
        assert_eq!(total, bytes);
    }

    #[test]
    fn exact_page_does_not_append_an_extra_descriptor() {
        let chain = high_speed_out(0x10000, 0x80000, 4096).unwrap();
        assert_eq!(chain.descriptors().len(), 1);
    }

    #[test]
    fn refuses_wrap_overlap_and_bad_sizes() {
        for (buffer, qtd, size, error) in [
            (0x10000, 0x90000, 0, Error::Length),
            (0x10000, 0x90000, MAX_TRANSFER + 1, Error::Length),
            (0xffff_d000, 0x90000, 4096, Error::Address),
            (0x10000, 0xffff_ffe0, 8192, Error::Address),
            (0x10000, 0x10020, 512, Error::Address),
            (0x10001, 0x90000, 512, Error::Address),
            (0x10000, 0x90001, 512, Error::Address),
        ] {
            assert!(matches!(high_speed_out(buffer, qtd, size), Err(e) if e == error));
        }
    }
}
