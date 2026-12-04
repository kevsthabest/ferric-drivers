# DWA-130 E1: offline non-aggregated USB transmit

This draft accepts an already-prepared legacy station frame. The tests build
it with the same `wifi-core` Ethernet/802.11 helper used by ATH5K. The RTL8712
layer validates the narrow frame profile, adds the 32-byte little-endian
descriptor, and copies the MPDU unchanged. It does not implement an extra
network or wireless stack, generate an FCS, assign the firmware MAC ID, claim
a USB interface, or send the result.

The declared best-effort route requires an exact match to a separately
reviewed descriptor profile. Only the reference four- and six-pipe maps are
accepted, with bulk OUT 06 as best effort; an arbitrary OUT endpoint or
a matching endpoint count alone is not enough. The matching is structural,
not device authentication. No DWA capture has confirmed either map.

The supported MPDU is unprotected, unfragmented, non-QoS To-DS data without
aggregation or HT controls. It may carry a LAN broadcast via a unicast RF
receiver. Hardware security, rate negotiation and authenticated traffic are
not qualified. Tests cover both reference rate words and no changes to the
caller buffer on refusal.

Refuse sizes where descriptor plus payload is an exact multiple of the USB
max-packet size. The upstream branches change the descriptor offset and USB
transfer length for that case, while the coalescer forms the header after 32
bytes. That evidence does not establish a safe on-wire placement for Ferric's
new backend. No inferred padding or ZLP is emitted. Prioritize a captured
non-boundary record and neighboring boundary lengths when the real backend
and a separately authorized bench window exist.

Primary layout references:
- [RTL8712 descriptor fields](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_xmit.h#L28-L65)
- [Data descriptor and rate words](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_xmit.c#L364-L498)
- [USB FIFO-to-pipe mapping](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/usb_ops_linux.c#L79-L123)
- [Boundary length handling](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/usb_ops_linux.c#L400-L418)
- [Original payload construction](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl871x_xmit.c#L569-L594)
