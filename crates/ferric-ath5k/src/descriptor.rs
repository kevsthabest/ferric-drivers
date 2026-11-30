//! AR5212 four-word transmit descriptor encoding used by the AR2413.

const ATH5K_RATE_CODE_1M: u8 = 0x1B;
pub const AR5K_4W_TX_DESC_CTL0_FRAME_LEN: u32 = 0x0000_0FFF;
pub const AR5K_4W_TX_DESC_CTL0_XMIT_POWER_S: u32 = 16;
pub const AR5K_4W_TX_DESC_CTL0_XMIT_POWER: u32 = 0x003F_0000;
pub const AR5K_4W_TX_DESC_CTL0_CLRDMASK: u32 = 0x0100_0000;
pub const AR5K_4W_TX_DESC_CTL1_BUF_LEN: u32 = 0x0000_0FFF;
pub const AR5K_4W_TX_DESC_CTL0_ENCRYPT_KEY_VALID: u32 = 0x4000_0000;
pub const AR5K_4W_TX_DESC_CTL1_ENCRYPT_KEY_IDX_S: u32 = 13;
pub const AR5K_4W_TX_DESC_CTL1_ENCRYPT_KEY_IDX: u32 = 0x000F_E000;
pub const AR5K_4W_TX_DESC_CTL1_NOACK: u32 = 0x0100_0000;
const ATH5K_RATE_CODE_36M: u8 = 0x0D;
pub const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES0_S: u32 = 16;
pub const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES0: u32 = 0x000F_0000;
const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES1_S: u32 = 20;
const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES1: u32 = 0x00F0_0000;
const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES2_S: u32 = 24;
const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES2: u32 = 0x0F00_0000;
const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES3_S: u32 = 28;
const AR5K_4W_TX_DESC_CTL2_XMIT_TRIES3: u32 = 0xF000_0000;
pub const AR5K_4W_TX_DESC_CTL3_XMIT_RATE0: u32 = 0x0000_001F;
const ATH5K_RATE_CODE_18M: u8 = 0x0E;
const AR5K_4W_TX_DESC_CTL3_XMIT_RATE1_S: u32 = 5;
const ATH5K_RATE_CODE_6M: u8 = 0x0B;
const AR5K_4W_TX_DESC_CTL3_XMIT_RATE2_S: u32 = 10;
const AR5K_4W_TX_DESC_CTL3_XMIT_RATE3_S: u32 = 15;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TxDesc4W {
    pub ctl0: u32,
    pub ctl1: u32,
    pub ctl2: u32,
    pub ctl3: u32,
}

pub const fn build_5212_tx_ctl(
    frame_len: usize,
    rate_code: u8,
    key_idx: Option<u8>,
    no_ack: bool,
) -> TxDesc4W {
    let mic_len = if key_idx.is_some() { 8usize } else { 0usize };
    // Per ath5k/base.c:826 + desc.c:294,310: hardware CCMP expects BOTH
    // CTL0.FRAME_LEN (+8 MIC +4 FCS) and CTL1.BUF_LEN (+8 MIC placeholder).
    let total_frame_len = (frame_len + mic_len + 4) as u32;
    let buf_len = (frame_len + mic_len) as u32;
    let tx_power = 60u32; // AR5K_TUNE_MAX_TXPOWER (TPC disabled; RATE3/4 cap CCK at 16 dBm)
    let tries0 = 10u32;
    let safe_rate = if (rate_code & 0x1F) == 0 {
        ATH5K_RATE_CODE_1M
    } else {
        rate_code
    };

    let mut ctl0 = (total_frame_len & AR5K_4W_TX_DESC_CTL0_FRAME_LEN)
        | ((tx_power << AR5K_4W_TX_DESC_CTL0_XMIT_POWER_S) & AR5K_4W_TX_DESC_CTL0_XMIT_POWER)
        | AR5K_4W_TX_DESC_CTL0_CLRDMASK;
    let mut ctl1 = buf_len & AR5K_4W_TX_DESC_CTL1_BUF_LEN;

    if let Some(kidx) = key_idx {
        ctl0 |= AR5K_4W_TX_DESC_CTL0_ENCRYPT_KEY_VALID;
        ctl1 |= ((kidx as u32) << AR5K_4W_TX_DESC_CTL1_ENCRYPT_KEY_IDX_S)
            & AR5K_4W_TX_DESC_CTL1_ENCRYPT_KEY_IDX;
    }
    if no_ack {
        ctl1 |= AR5K_4W_TX_DESC_CTL1_NOACK;
    }

    let mut ctl2;
    let mut ctl3;
    if safe_rate == ATH5K_RATE_CODE_36M {
        // 4-stage hardware Multi-Rate Retry (MRR) ladder for 802.11g data frames:
        // 36M OFDM (3 tries) -> 18M OFDM (3 tries) -> 6M OFDM (3 tries) -> 1M CCK (5 tries).
        ctl2 = ((3u32 << AR5K_4W_TX_DESC_CTL2_XMIT_TRIES0_S) & AR5K_4W_TX_DESC_CTL2_XMIT_TRIES0)
            | ((3u32 << AR5K_4W_TX_DESC_CTL2_XMIT_TRIES1_S) & AR5K_4W_TX_DESC_CTL2_XMIT_TRIES1)
            | ((3u32 << AR5K_4W_TX_DESC_CTL2_XMIT_TRIES2_S) & AR5K_4W_TX_DESC_CTL2_XMIT_TRIES2)
            | ((5u32 << AR5K_4W_TX_DESC_CTL2_XMIT_TRIES3_S) & AR5K_4W_TX_DESC_CTL2_XMIT_TRIES3);
        ctl3 = ((ATH5K_RATE_CODE_36M as u32) & AR5K_4W_TX_DESC_CTL3_XMIT_RATE0)
            | (((ATH5K_RATE_CODE_18M as u32) & 0x1F) << AR5K_4W_TX_DESC_CTL3_XMIT_RATE1_S)
            | (((ATH5K_RATE_CODE_6M as u32) & 0x1F) << AR5K_4W_TX_DESC_CTL3_XMIT_RATE2_S)
            | (((ATH5K_RATE_CODE_1M as u32) & 0x1F) << AR5K_4W_TX_DESC_CTL3_XMIT_RATE3_S);
    } else {
        ctl2 = (tries0 << AR5K_4W_TX_DESC_CTL2_XMIT_TRIES0_S) & AR5K_4W_TX_DESC_CTL2_XMIT_TRIES0;
        ctl3 = (safe_rate as u32) & AR5K_4W_TX_DESC_CTL3_XMIT_RATE0;
        // Hardware multi-rate fallback: if a higher rate (e.g. 6M OFDM) fails to
        // get an ACK, automatically fall back to 7 retries at 1M CCK (0x1B).
        if safe_rate != ATH5K_RATE_CODE_1M {
            ctl2 |= (7u32 << AR5K_4W_TX_DESC_CTL2_XMIT_TRIES1_S) & AR5K_4W_TX_DESC_CTL2_XMIT_TRIES1;
            ctl3 |= ((ATH5K_RATE_CODE_1M as u32) & 0x1F) << AR5K_4W_TX_DESC_CTL3_XMIT_RATE1_S;
        }
    }

    TxDesc4W {
        ctl0,
        ctl1,
        ctl2,
        ctl3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn largest_representable_frame_with_and_without_ccmp() {
        for (payload, key) in [(4091, None), (4083, Some(127))] {
            let desc = build_5212_tx_ctl(payload, 0, key, false);
            assert_eq!(desc.ctl0 & AR5K_4W_TX_DESC_CTL0_FRAME_LEN, 4095);
            assert_eq!(desc.ctl1 & AR5K_4W_TX_DESC_CTL1_BUF_LEN, 4091);
            assert_eq!(desc.ctl0 & AR5K_4W_TX_DESC_CTL0_ENCRYPT_KEY_VALID != 0, key.is_some());
            assert_eq!((desc.ctl1 & AR5K_4W_TX_DESC_CTL1_ENCRYPT_KEY_IDX) >> 13,
                       u32::from(key.unwrap_or(0)));
            assert_eq!(desc.ctl3, 0x1b);
        }
    }
}
