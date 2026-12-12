//! Packet-bench counters only. Observe data the driver already read; no
//! frame payload, address, nonce, key or additional descriptor accesses.
use core::cell::UnsafeCell;
use ferric_ath5k::connection::AuthTx;

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Stats {
    tx: u32, tx_ok: u32, tx_retry: u32, tx_fail: u32, tx_pending: u32,
    tx_not_sent: u32, tx_bad_status: u32, tx_bad_word: u32,
    polls: u32, rx: u32, rx_ok: u32, crc: u32, phy: u32, decrypt: u32,
    mic: u32, key: u32, delivered: u32, rx_bad_status: u32,
}
const _: () = assert!(core::mem::size_of::<Stats>() == 18 * 4);
impl Stats {
    const ZERO: Self = Self {
        tx:0, tx_ok:0, tx_retry:0, tx_fail:0, tx_pending:0, tx_not_sent:0,
        tx_bad_status:0, tx_bad_word:0, polls:0, rx:0, rx_ok:0, crc:0, phy:0,
        decrypt:0, mic:0, key:0, delivered:0, rx_bad_status:0,
    };
    fn tx(&mut self, result: AuthTx, raw: Option<u32>) {
        inc(&mut self.tx);
        match result {
            AuthTx::DoneOk => inc(&mut self.tx_ok),
            AuthTx::NoDone => inc(&mut self.tx_pending),
            AuthTx::NotSubmitted => inc(&mut self.tx_not_sent),
            AuthTx::BadStatus => inc(&mut self.tx_bad_status),
            AuthTx::DoneNotOk => {
                inc(&mut self.tx_fail);
                if let Some(raw) = raw {
                    self.tx_bad_word = raw;
                    if raw & 2 != 0 { inc(&mut self.tx_retry); }
                }
            }
            AuthTx::Unclassified => {}
        }
    }
    fn rx(&mut self, stat: u32) {
        inc(&mut self.rx);
        if stat == u32::MAX { inc(&mut self.rx_bad_status); return; }
        if stat & 2 != 0 { inc(&mut self.rx_ok); return; }
        if stat & 4 != 0 { inc(&mut self.crc); }
        if stat & 8 != 0 { inc(&mut self.decrypt); }
        if stat & 16 != 0 { inc(&mut self.phy); }
        if stat & 32 != 0 { inc(&mut self.mic); }
        if stat & 0x8000_0000 != 0 { inc(&mut self.key); }
    }
}
fn inc(x: &mut u32) { *x = x.wrapping_add(1); }
struct Counters(UnsafeCell<Stats>);
// Transport callbacks, packet reflection accounting and snapshot dispatch
// enter with interrupts disabled, and never hold this borrow over a callback.
unsafe impl Sync for Counters {}
static COUNTERS: Counters = Counters(UnsafeCell::new(Stats::ZERO));
pub(crate) fn tx(status: AuthTx, word: Option<u32>) {
    unsafe { (*COUNTERS.0.get()).tx(status, word) }
}
pub(crate) fn rx(status: u32) { unsafe { (*COUNTERS.0.get()).rx(status) } }
pub(crate) fn poll() { unsafe { inc(&mut (*COUNTERS.0.get()).polls) } }
pub(crate) fn delivered() { unsafe { inc(&mut (*COUNTERS.0.get()).delivered) } }
pub(crate) fn snapshot() -> Stats { unsafe { *COUNTERS.0.get() } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_failed_tx_and_crc_separately_from_crypto() {
        let mut v = Stats::ZERO;
        v.tx(AuthTx::DoneOk, None);
        v.tx(AuthTx::DoneNotOk, Some(0x1010_0a02));
        v.tx(AuthTx::NoDone, None);
        v.tx(AuthTx::NotSubmitted, None);
        v.rx(3);
        v.rx(5);
        v.rx(0x8000_0029);
        assert_eq!((v.tx, v.tx_ok, v.tx_retry, v.tx_pending, v.tx_not_sent, v.tx_bad_word),
                   (4, 1, 1, 1, 1, 0x1010_0a02));
        assert_eq!((v.rx, v.rx_ok, v.crc, v.decrypt, v.mic, v.key, v.phy),
                   (3, 1, 1, 1, 1, 1, 0));
    }
}
