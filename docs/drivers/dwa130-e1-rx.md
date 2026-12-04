# DWA-130 E1: USB receive record decoder

Status: offline only. Based on the Linux v6.12
[RTL8712 receive layout](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_recv.c#L920-L1007),
[descriptor sizes](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_recv.h#L24-L30)
and [USB event split](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/usb_ops_linux.c#L168-L199).

The USB transport hands over exactly the bytes received, not the entire
allocated buffer. The decoder validates the complete packet count, each
24-byte descriptor, the driver-info length in eight-byte units, and the
128-byte inter-record stride. The final record must end exactly at the payload
or after complete final alignment padding; other endings are refused until
real captures say otherwise. It rejects truncated records and surplus data
before yielding any record. A firmware event marker goes to the separate
firmware event path and is never interpreted as 802.11 traffic.

The output is raw 802.11 payload plus CRC and software-decryption hints.
Those hints are not authentication. No frame delivery, security decisions,
fragment reassembly or scanning are hooked to this decoder. Once an actual
capture confirms layout, FCS/MIC and protection semantics, route validated
frames through the existing Wi-Fi frame/security helpers and the shared DOS
packet service. The only adapter-specific work at this boundary is USB
framing. The fake wire fixtures are derived from field definitions, not
captured adapter output.
