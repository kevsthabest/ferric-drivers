// SPDX-License-Identifier: GPL-2.0-only
//! Pure USB class helpers extracted from Ferric's USBDDOS-derived OHCI source.
//! No controller access, DMA, allocator, interrupt vectors, or DOS services.
//! Provenance: NOTICES.md, USB core section.

#![no_std]

pub mod msc;
pub mod ohci_stop;

/// Decode a USB HID mouse report into `(dx, dy, dz, buttons)`.
/// When `max_pkt >= 4` and at least 4 bytes are present, byte 3 is decoded as
/// the signed 8-bit scroll wheel delta (`dz`); otherwise `dz` is `0`.
pub fn decode_usb_mouse_report(buf: &[u8], max_pkt: u16) -> Option<(i32, i32, i32, u8)> {
    if buf.len() < 3 {
        return None;
    }
    let buttons = buf[0] & 0x07;
    let dx = (buf[1] as i8) as i32;
    let dy = (buf[2] as i8) as i32;
    let dz = if max_pkt >= 4 && buf.len() >= 4 {
        (buf[3] as i8) as i32
    } else {
        0
    };
    Some((dx, dy, dz, buttons))
}

/// Parsed primary interface + composite HID Boot Mouse / Boot Keyboard endpoints
/// from a USB Configuration descriptor.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ParsedConfig {
    pub config_val: u8,
    pub if_class: u8,
    pub if_sub: u8,
    pub if_proto: u8,
    pub int_ep: u8,
    pub int_maxpkt: u16,
    pub int_interval: u8,
    pub kbd_if: u8,
    pub kbd_ep: u8,
    pub kbd_maxpkt: u16,
    pub mouse_if: u8,
    pub mouse_ep: u8,
    pub mouse_maxpkt: u16,
    pub joy_if: u8,
    pub joy_ep: u8,
    pub joy_maxpkt: u16,
    pub msc_if: u8,
    pub msc_ep_in: u8,
    pub msc_ep_out: u8,
    pub msc_maxpkt: u16,
}

/// Parse a USB Configuration descriptor buffer (starting with the 9-byte config
/// header) across ALL interfaces to extract `bConfigurationValue`, the primary
/// Interface's class/sub/proto + Interrupt IN endpoint, AND dedicated HID Boot
/// Keyboard (`03/01/01`), HID Boot Mouse (`03/01/02`), and HID Gamepad/Joystick
/// (`03/00/00`) endpoints on standalone or composite devices.
pub fn parse_usb_config_desc(buf: &[u8]) -> Option<ParsedConfig> {
    if buf.len() < 9 || buf[0] < 9 || buf[1] != 2 {
        return None;
    }
    let total_len = (u16::from_le_bytes([buf[2], buf[3]]) as usize).min(buf.len());
    let mut out = ParsedConfig {
        config_val: buf[5],
        if_class: 0,
        if_sub: 0,
        if_proto: 0,
        int_ep: 0,
        int_maxpkt: 0,
        int_interval: 0,
        kbd_if: 0,
        kbd_ep: 0,
        kbd_maxpkt: 0,
        mouse_if: 0,
        mouse_ep: 0,
        mouse_maxpkt: 0,
        joy_if: 0,
        joy_ep: 0,
        joy_maxpkt: 0,
        msc_if: 0,
        msc_ep_in: 0,
        msc_ep_out: 0,
        msc_maxpkt: 0,
    };
    let mut off = buf[0] as usize;
    let mut have_primary = false;
    let mut cur_if_num: u8 = 0;
    let mut cur_if_class: u8 = 0;
    let mut cur_if_sub: u8 = 0;
    let mut cur_if_proto: u8 = 0;
    let mut in_primary = false;
    while off + 2 <= total_len {
        let dlen = buf[off] as usize;
        let dtype = buf[off + 1];
        if dlen < 2 || off + dlen > total_len {
            break;
        }
        if dtype == 4 && dlen >= 9 {
            // Interface descriptor
            cur_if_num = buf[off + 2];
            cur_if_class = buf[off + 5];
            cur_if_sub = buf[off + 6];
            cur_if_proto = buf[off + 7];
            if !have_primary {
                out.if_class = cur_if_class;
                out.if_sub = cur_if_sub;
                out.if_proto = cur_if_proto;
                have_primary = true;
                in_primary = true;
            } else {
                in_primary = false;
            }
        } else if dtype == 5 && dlen >= 7 && have_primary {
            // Endpoint descriptor: Interrupt IN (HID) or Bulk IN/OUT (Mass Storage BOT)
            let ep_addr = buf[off + 2];
            let bm_attr = buf[off + 3];
            let ep = ep_addr & 0x0F;
            let mp = u16::from_le_bytes([buf[off + 4], buf[off + 5]]) & 0x07FF;
            let iv = buf[off + 6];
            if (ep_addr & 0x80) != 0 && (bm_attr & 0x03) == 3 {
                if in_primary && out.int_ep == 0 {
                    out.int_ep = ep;
                    out.int_maxpkt = mp;
                    out.int_interval = iv;
                }
                if cur_if_class == 0x03 && cur_if_sub == 0x01 && cur_if_proto == 0x01 && out.kbd_ep == 0 {
                    out.kbd_if = cur_if_num;
                    out.kbd_ep = ep;
                    out.kbd_maxpkt = mp;
                } else if cur_if_class == 0x03 && cur_if_sub == 0x01 && cur_if_proto == 0x02 && out.mouse_ep == 0 {
                    out.mouse_if = cur_if_num;
                    out.mouse_ep = ep;
                    out.mouse_maxpkt = mp;
                } else if cur_if_class == 0x03 && cur_if_sub == 0x00 && cur_if_proto == 0x00 && out.joy_ep == 0 {
                    out.joy_if = cur_if_num;
                    out.joy_ep = ep;
                    out.joy_maxpkt = mp;
                }
            } else if (bm_attr & 0x03) == 2 && cur_if_class == 0x08 && cur_if_proto == 0x50 {
                // USB Mass Storage Bulk-Only Transport (class 0x08, protocol 0x50)
                out.msc_if = cur_if_num;
                if (ep_addr & 0x80) != 0 && out.msc_ep_in == 0 {
                    out.msc_ep_in = ep;
                    out.msc_maxpkt = mp;
                } else if (ep_addr & 0x80) == 0 && out.msc_ep_out == 0 {
                    out.msc_ep_out = ep;
                    if out.msc_maxpkt == 0 {
                        out.msc_maxpkt = mp;
                    }
                }
            }
        }
        off += dlen;
    }
    Some(out)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_mouse_and_mass_storage_keep_their_own_endpoints() {
        let raw = [
            9, 2, 48, 0, 2, 1, 0, 0x80, 50,
            9, 4, 0, 0, 1, 3, 1, 2, 0,
            7, 5, 0x81, 3, 4, 0, 10,
            9, 4, 1, 0, 2, 8, 6, 0x50, 0,
            7, 5, 0x82, 2, 64, 0, 0,
            7, 5, 0x03, 2, 64, 0, 0,
        ];
        let c = parse_usb_config_desc(&raw).unwrap();
        assert_eq!((c.config_val, c.if_class, c.mouse_if, c.mouse_ep, c.mouse_maxpkt),
                   (1, 3, 0, 1, 4));
        assert_eq!((c.msc_if, c.msc_ep_in, c.msc_ep_out, c.msc_maxpkt), (1, 2, 3, 64));
    }

    #[test]
    fn partial_tail_does_not_create_an_endpoint() {
        let raw = [9, 2, 25, 0, 1, 1, 0, 0x80, 50,
                   9, 4, 0, 0, 1, 3, 1, 2, 0, 7, 5, 0x81];
        assert_eq!(parse_usb_config_desc(&raw).unwrap().mouse_ep, 0);
        assert!(parse_usb_config_desc(&raw[..8]).is_none());
    }

    #[test]
    fn boot_mouse_keeps_signed_motion_and_optional_wheel() {
        assert_eq!(decode_usb_mouse_report(&[0x84, 0x80, 0x7f, 0xff], 4), Some((-128, 127, -1, 4)));
        assert_eq!(decode_usb_mouse_report(&[0x84, 0x80, 0x7f, 0xff], 3), Some((-128, 127, 0, 4)));
        assert_eq!(decode_usb_mouse_report(&[0x84, 0x80], 4), None);
    }
}
