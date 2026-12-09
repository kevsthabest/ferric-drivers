//! Software authentication for a retained RX ring after reassociation.
//! Offline candidate: hardware must deliver original, encrypted MPDUs.
//! The existing hardware-decrypted RX path does not call this module.
use crate::packet::{self, RxEthAction};
use wifi_core::{aes::ccmp_decrypt_frame, frame::{parse_header, TYPE_DATA}, handshake::Wpa2Handshake};

const MAX_PN: u64 = (1 << 48) - 1;

/// Can be retained without keeping the old GTK in the parked link state.
#[derive(Clone, Copy)]
pub struct GroupReplay {
    key_tag: [u8;20],
    floor: u64,
}

fn group_tag(key: &[u8;16]) -> [u8;20] {
    wifi_core::hmac_sha1(key,&[b"Ferric standalone RX group key identity v1"])
}

pub struct ReconnectRx {
    pairwise: [u8; 16],
    group: [u8; 16],
    group_index: u8,
    pairwise_floor: u64,
    group_floor: u64,
}

impl ReconnectRx {
    /// Caller must supply a fresh, authenticated pairwise key and the GTK's
    /// authenticated receive sequence counter from this association. The AP
    /// can keep the same GTK across associations, so never assume a zero
    /// group floor. None means group reception cannot be admitted.
    pub fn from_handshake(
        handshake: &Wpa2Handshake, pairwise: [u8;16], group: [u8;16], group_index: u8,
    ) -> Option<Self> {
        Self::new(pairwise, group, group_index, handshake.group_rsc())
    }

    fn new(
        pairwise: [u8; 16], group: [u8; 16], group_index: u8, group_rsc: Option<u64>,
    ) -> Option<Self> {
        let group_floor = group_rsc?;
        if !(1..=3).contains(&group_index) || group_floor > MAX_PN {
            return None;
        }
        Some(Self { pairwise, group, group_index, pairwise_floor: 0, group_floor })
    }

    pub fn begin(
        pairwise:[u8;16], group:[u8;16], index:u8, rsc:Option<u64>,
        previous:Option<GroupReplay>,
    )->Option<Self>{
        let mut next=Self::new(pairwise,group,index,rsc)?;
        if let Some(old)=previous.filter(|p|p.key_tag==group_tag(&group)){
            next.group_floor=next.group_floor.max(old.floor);
        }
        Some(next)
    }

    pub fn group_replay(&self)->GroupReplay {
        GroupReplay{key_tag:group_tag(&self.group),floor:self.group_floor}
    }

    pub fn rotate_group(&mut self,group:[u8;16],index:u8,rsc:Option<u64>)->bool{
        let Some(next)=Self::begin(self.pairwise,group,index,rsc,Some(self.group_replay())) else{
            return false;
        };
        self.group=next.group;
        self.group_index=next.group_index;
        self.group_floor=next.group_floor;
        true
    }

    /// Authenticate in a private scratch copy before consuming or exposing
    /// plaintext. The input includes the FCS and the original encrypted MIC,
    /// and must not have been decrypted or transformed by the NIC.
    pub fn receive(
        &mut self, out: &mut [u8], raw: &mut [u8], sta: &[u8; 6], ap: &[u8; 6],
    ) -> Option<(RxEthAction, usize)> {
        if !(52..=1600).contains(&raw.len()) {
            return None;
        }
        let (h, _) = parse_header(raw)?;
        // Legacy three-address, unfragmented, non-QoS data only. The
        // existing AES implementation uses a fixed 24-byte MAC header.
        if h.frame_type != TYPE_DATA || h.subtype != 0 || !h.from_ds || h.to_ds
            || !h.protected || raw[1] & 0x84 != 0 || h.seq & 0xf != 0
            || h.addr2 != *ap
            || raw[26] != 0 || raw[27] & 0x3f != 0x20 {
            return None;
        }

        let pn = u64::from_le_bytes([raw[24], raw[25], raw[28], raw[29], raw[30], raw[31], 0, 0]);
        let key_id = raw[27] >> 6;
        let (key, floor) = if h.addr1 == *sta && sta[0] & 1 == 0 && key_id == 0 {
            (&self.pairwise, &mut self.pairwise_floor)
        } else if h.addr1[0] & 1 != 0 && key_id == self.group_index {
            (&self.group, &mut self.group_floor)
        } else {
            return None;
        };
        if pn <= *floor {
            return None;
        }

        let enc_len = raw.len() - 4; // FCS never enters CCMP
        ccmp_decrypt_frame(key, raw, enc_len)?;
        // A valid but uninteresting packet still consumes its sequence number.
        *floor = pn;
        packet::receive_eth(out, raw, sta, ap, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wifi_core::aes::ccmp_encrypt_frame;

    const STA: [u8; 6] = [2, 1, 2, 3, 4, 5];
    const AP: [u8; 6] = [2, 6, 7, 8, 9, 10];
    const SOURCE: [u8; 6] = [2, 11, 12, 13, 14, 15];
    const OLD: [u8; 16] = [0x11; 16];
    const NEW: [u8; 16] = [0x22; 16];
    const GROUP: [u8; 16] = [0x33; 16];

    fn frame(key: &[u8; 16], pn: u64, id: u8, dst: [u8; 6]) -> [u8; 56] {
        let mut b = [0; 56];
        b[..2].copy_from_slice(&[0x08, 0x42]); // Data, FromDS, Protected
        b[4..10].copy_from_slice(&dst);
        b[10..16].copy_from_slice(&AP);
        b[16..22].copy_from_slice(&SOURCE);
        let p = pn.to_le_bytes();
        b[24] = p[0];
        b[25] = p[1];
        b[27] = 0x20 | (id << 6);
        b[28..32].copy_from_slice(&p[2..6]);
        b[32..44].copy_from_slice(&[0xaa,0xaa,3,0,0,0,0x08,0x00,1,2,3,4]);
        assert_eq!(ccmp_encrypt_frame(key, &mut b, 44), Some(52));
        b
    }

    #[test]
    fn same_ap_old_key_cannot_deliver_or_advance_the_new_epoch() {
        let mut old = ReconnectRx::new(OLD, GROUP, 2, Some(10)).unwrap();
        let mut new = ReconnectRx::new(NEW, GROUP, 2, Some(20)).unwrap();
        let mut out = [0x55; 1600];
        let stale = frame(&OLD, 250, 0, STA);
        assert_eq!(old.receive(&mut out, &mut { stale }, &STA, &AP),
                   Some((RxEthAction::Deliver, 60)));
        out.fill(0x55);
        assert_eq!(new.receive(&mut out, &mut { stale }, &STA, &AP), None);
        assert_eq!(out, [0x55; 1600]);
        let fresh = frame(&NEW, 1, 0, STA);
        assert_eq!(new.receive(&mut out, &mut { fresh }, &STA, &AP),
                   Some((RxEthAction::Deliver, 60)));
        assert_eq!(&out[..18], &[2,1,2,3,4,5,2,11,12,13,14,15,8,0,1,2,3,4]);
        assert_eq!(new.receive(&mut out, &mut { fresh }, &STA, &AP), None);
    }

    #[test]
    fn reused_gtk_uses_association_rsc_and_separate_replay_floor() {
        assert!(ReconnectRx::new(NEW, GROUP, 2, None).is_none());
        assert!(ReconnectRx::new(NEW, GROUP, 2, Some(MAX_PN + 1)).is_none());
        let mut r = ReconnectRx::new(NEW, GROUP, 2, Some(20)).unwrap();
        let mut out = [0; 1600];
        for pn in [19, 20] {
            assert_eq!(r.receive(&mut out, &mut frame(&GROUP, pn, 2, [255; 6]), &STA, &AP), None);
        }
        let fresh = frame(&GROUP, 21, 2, [255; 6]);
        assert_eq!(r.receive(&mut out, &mut { fresh }, &STA, &AP),
                   Some((RxEthAction::Deliver, 60)));
        assert_eq!(r.receive(&mut out, &mut { fresh }, &STA, &AP), None);
        assert_eq!(r.receive(&mut out, &mut frame(&NEW, 1, 0, STA), &STA, &AP),
                   Some((RxEthAction::Deliver, 60)));
    }

    #[test]
    fn same_group_key_retains_the_higher_floor_on_reconnect_and_rekey() {
        let mut out=[0u8;1600];
        let mut old=ReconnectRx::new(OLD,GROUP,2,Some(20)).unwrap();
        let last=frame(&GROUP,24,2,[255;6]);
        assert!(old.receive(&mut out,&mut { last },&STA,&AP).is_some());
        let mut new=ReconnectRx::begin(NEW,GROUP,2,Some(21),Some(old.group_replay())).unwrap();
        assert!(new.receive(&mut out,&mut { last },&STA,&AP).is_none());
        assert!(new.rotate_group(GROUP,3,Some(22)));
        assert!(new.receive(&mut out,&mut frame(&GROUP,24,3,[255;6]),&STA,&AP).is_none());
        assert!(new.receive(&mut out,&mut frame(&GROUP,25,3,[255;6]),&STA,&AP).is_some());
        assert!(!new.rotate_group(GROUP,2,None));
        assert!(new.receive(&mut out,&mut frame(&GROUP,26,3,[255;6]),&STA,&AP).is_some());
    }

    #[test]
    fn rejects_wrong_shape_slot_and_mic_without_advancing_replay_floor() {
        let mut r = ReconnectRx::new(NEW, GROUP, 2, Some(20)).unwrap();
        let mut out = [0; 1600];
        let good = frame(&NEW, 25, 0, STA);
        for (offset, xor) in [(0,0x80), (1,0x04), (22,1), (27,0x40), (12,1), (40,1), (49,1)] {
            let mut candidate = good;
            candidate[offset] ^= xor;
            assert_eq!(r.receive(&mut out, &mut candidate, &STA, &AP), None);
        }
        assert_eq!(r.receive(&mut out, &mut { good }, &STA, &AP),
                   Some((RxEthAction::Deliver, 60)));
    }
}
