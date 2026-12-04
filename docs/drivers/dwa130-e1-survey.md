# DWA-130 E1 scan event replay

This is the receive-side, offline portion of the [DWA-130 E1 spec](dwa130-e1-spec.md).
It does not initiate a scan, upload firmware, touch USB, associate to an AP, or
record a DynaBook result. Work on the [USB provider](dwa130-e1-u0.md) is separate.

## Format and refusal rules

The input is one or more **stripped C2H event areas**, in receive order.
The future capture path must remove each USB RX descriptor, driver-info
prefix, and outer padding using verified receive lengths. Do not pass a
whole USB transfer to the utility or infer event boundaries from an arbitrary
byte pattern. Bit 31 of the format's first word indicates continuation
inside that area; a new USB receive can carry a new area. Sequence tracking
covers both scan and non-scan events and wraps modulo 128. A missing,
duplicated, or reordered event invalidates this replay; it never silently
resynchronizes. Use the expected starting sequence from the firmware
session, not an estimate based on the visible network count.

Survey records have a bounded fixed header, a byte-string SSID and a
variable IE suffix. The prototype requires self-consistent reported sizes,
an individual nonzero BSSID, and a 2.4 GHz channel from 1 to 14. It preserves
the raw signed firmware RSSI value and does not interpret it as calibrated
signal strength. Unknown events advance the validated sequence but cannot
stand in for scan completion. It requires one explicit survey-done event
and reports the firmware count and the number of decoded records separately
(no deduplication). An empty, completed survey is not radio qualification.
The actual E1 event packaging and size conventions still need capture
verification; don't loosen the parser just to make a synthetic pass.

Wire-layout references: Linux v6.12
[header decode](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_cmd.c),
[event codes](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_event.h),
[per-area continuation](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl8712_recv.c),
[completion body](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/rtl871x_event.h),
and [survey payload](https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/wlan_bssdef.h).

## Host-only use

```sh
sh scripts/test-drivers.sh --host-only
host=$(rustc -vV | sed -n 's/^host: //p')
cargo run --locked --target "$host" -p ferric-rtl8712 --example inspect -- \
  survey 8 first-c2h.bin second-c2h.bin
```

The first argument is the expected initial sequence in decimal (`8` in
this example); then pass consecutive areas from one survey. Keep raw network
captures private. Output includes aggregate counts, channel mask (bit zero
for channel 1), and count agreement; it never prints SSIDs or BSSIDs. A
missing completion, bad sequence, or malformed scan yields a nonzero exit
and no summary. A count disagreement is displayed for review, not treated as
a passed scan.

{completed} Host replay and synthetic success/refusal tests.
{open} After the approved identity and firmware-ready gates, wire the USB
receive boundary and compare against a private capture of a passive scan in
the isolated E1 test boot. No machine or boot configuration changes here.

### Replay exact saved USB transfers

Use `inspect survey-usb <first-sequence> <transfer.bin> [more-transfer.bin ...]`
when each file is one complete USB receive transfer in capture order, saved to
its actual received length. The outer RTL8712 descriptor and driver-info bytes
are handled by the [USB record decoder](dwa130-e1-rx.md). Well-formed 802.11 data
transfers are ignored; only firmware events advance the event sequence.
Malformed USB framing or an invalid event discards the survey. Unknown trailing
bytes are refused rather than guessed to be USB padding. The older
`inspect survey` still accepts pre-stripped C2H event areas. Neither mode
validates radios, installs a driver, or modifies hardware.
