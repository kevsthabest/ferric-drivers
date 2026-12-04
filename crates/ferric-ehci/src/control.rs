//! Pure EP0 qTD construction for a future USB provider. No MMIO or
//! scheduling. Keep ownership and retirement in the actual provider.
use crate::queue::{Pid, Qtd, qtd_token};

pub const MAX_CONTROL_DATA: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Length,
    Address,
}

#[derive(Debug)]
pub struct Chain {
    pub setup: Qtd,
    pub data: Option<Qtd>,
    pub status: Qtd,
}

pub fn control_chain(
    setup_packet: &[u8; 8],
    setup_buffer: u32,
    data_buffer: Option<(u32, usize)>,
    data_qtd: u32,
    status_qtd: u32,
) -> Result<Chain, Error> {
    let requested = u16::from_le_bytes([setup_packet[6], setup_packet[7]]);
    let bytes = data_buffer.map_or(0, |(_, len)| len);
    if usize::from(requested) != bytes
        || bytes > MAX_CONTROL_DATA
        || (bytes == 0 && data_buffer.is_some())
    {
        return Err(Error::Length);
    }
    let valid_link = |p: u32| p != 0 && p & 31 == 0;
    // Qtd::set_buffer fills all five page pointers, even for a short stage.
    let valid_buffer = |p: u32| p != 0 && (p & !0xfff) <= u32::MAX - 0x4000;
    if !valid_link(status_qtd)
        || !valid_buffer(setup_buffer)
        || data_buffer.is_some_and(|(p, _)| {
            !valid_buffer(p) || !valid_link(data_qtd) || data_qtd == status_qtd
        })
    {
        return Err(Error::Address);
    }
    let is_in = setup_packet[0] & 0x80 != 0;
    let mut setup = Qtd::IDLE;
    setup.next = if bytes == 0 { status_qtd } else { data_qtd };
    setup.token = qtd_token(Pid::Setup, 3, false, 8, false);
    setup.set_buffer(setup_buffer);
    let data = data_buffer.map(|(addr, _)| {
        let mut q = Qtd::IDLE;
        q.next = status_qtd;
        if is_in {
            q.alt_next = status_qtd; // A short IN packet advances to STATUS.
        }
        q.token = qtd_token(
            if is_in { Pid::In } else { Pid::Out },
            3,
            false,
            requested,
            true,
        );
        q.set_buffer(addr);
        q
    });
    let mut status = Qtd::IDLE;
    let status_pid = if bytes != 0 && is_in {
        Pid::Out
    } else {
        Pid::In
    };
    status.token = qtd_token(status_pid, 3, true, 0, true);
    Ok(Chain {
        setup,
        data,
        status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::LINK_TERMINATED;

    fn pid(q: Qtd) -> u32 {
        (q.token >> 8) & 3
    }

    #[test]
    fn vendor_write_uses_data_out_then_status_in() {
        let c = control_chain(
            &[0x40, 5, 0, 0, 0, 0, 4, 0],
            0x1000,
            Some((0x4000, 4)),
            0x8020,
            0x8040,
        )
        .unwrap();
        assert_eq!(pid(c.setup), Pid::Setup as u32);
        assert_eq!(c.setup.next, 0x8020);
        assert_eq!(c.setup.token >> 31, 0);
        let data = c.data.unwrap();
        assert_eq!(pid(data), Pid::Out as u32);
        assert_eq!(data.next, 0x8040);
        assert_eq!(data.alt_next, LINK_TERMINATED);
        assert_eq!(data.pages[0], 0x4000);
        assert_eq!(Qtd::bytes_remaining(data.token), 4);
        assert_eq!(data.token >> 31, 1);
        assert_eq!(pid(c.status), Pid::In as u32);
        assert_eq!(c.status.token >> 31, 1);
        assert_eq!(c.status.next, LINK_TERMINATED);
    }

    #[test]
    fn vendor_read_allows_short_packet_to_reach_status_out() {
        let c = control_chain(
            &[0xc0, 5, 0, 0, 0, 0, 4, 0],
            0x1000,
            Some((0x4000, 4)),
            0x8020,
            0x8040,
        )
        .unwrap();
        let data = c.data.unwrap();
        assert_eq!(pid(data), Pid::In as u32);
        assert_eq!(data.alt_next, 0x8040);
        assert_eq!(pid(c.status), Pid::Out as u32);
    }

    #[test]
    fn no_data_uses_status_in() {
        for req_type in [0, 0x80] {
            let c =
                control_chain(&[req_type, 5, 0, 0, 0, 0, 0, 0], 0x1000, None, 0, 0x8040).unwrap();
            assert!(c.data.is_none());
            assert_eq!(c.setup.next, 0x8040);
            assert_eq!(pid(c.status), Pid::In as u32);
        }
    }

    #[test]
    fn refuses_invalid_lengths_and_physical_addresses() {
        let req = [0x40, 5, 0, 0, 0, 0, 4, 0];
        assert!(matches!(
            control_chain(&req, 0x1000, None, 0x8020, 0x8040),
            Err(Error::Length)
        ));
        assert!(matches!(
            control_chain(&req, 0x1000, Some((0x4000, 3)), 0x8020, 0x8040),
            Err(Error::Length)
        ));
        assert!(matches!(
            control_chain(&req, 0x1000, Some((0x4000, 4)), 0x8020, 0x8020),
            Err(Error::Address)
        ));
        assert!(matches!(
            control_chain(&req, 0x1000, Some((0xffff_f000, 4)), 0x8020, 0x8040),
            Err(Error::Address)
        ));
        assert!(matches!(
            control_chain(&req, 0x1000, Some((0x4000, 4)), 0x8021, 0x8040),
            Err(Error::Address)
        ));
    }
}
