# DWA-130 E1: descriptor-only capture and replay

**Status:** descriptor capture and offline replay passed for one physical E1.
Firmware and radio operations remain untested.
This preflight is separate from the active ATH5K transfer and does not need
the DynaBook. Capture only the USB standard device and configuration
descriptor bytes on an isolated host where no WLAN function driver binds.
Do not use the current DynaBook session or change its boot profiles.

## Collect twice from the actual stick

1. Confirm the label says DWA-130 **H/W E1**. The expected USB ID is
   **07d1:3300**, based on the [Linux RTL8712 ID table][linux-id]. Read the ID
   from the actual device. If it differs, stop and report the ID rather than
   widening the allowlist. D-Link's [5.10 package][dlink] is not a firmware
   hash or a substitute for USB `bcdDevice`.
2. In one enumeration record the negotiated bus speed (full or high, not
   the speed advertised by the label), the complete 18-byte device
   descriptor, and configuration index zero including every subordinate
   descriptor through `wTotalLength`. Save **raw binary bytes**, not hex
   text, USB capture wrappers, or a tool's decoded report. The configuration
   header alone is not a capture. Do not request string descriptors, vendor
   commands, EEPROM/eFuse reads, or firmware upload. Record the host/tool,
   date, and SHA-256 of both files privately.
3. Disconnect and reconnect the stick on that isolated host, keeping the
   same port and observed speed. Collect fresh files, not copies of the
   first capture. Stop if speed, ID, or layout changes. Keep raw captures
   private; report the sanitized replay output and any refusal. Do not turn
   a synthetic fixture or matching capture pair into a hardware pass.

An ordinary OS enumeration may itself assign an address and select a
configuration. This procedure does not ask the operator to send any extra
device writes or perform a radio operation. Physical capture should wait
until the adapter and isolated setup are available.

## Replay with no USB access

```sh
host=$(rustc -vV | sed -n 's/^host: //p')
cargo run --locked --target "$host" -p ferric-rtl8712 --example inspect -- \
  usb-compare high first-device.bin first-config.bin \
              high second-device.bin second-config.bin
```

Replace each `high` with that capture's actual speed. The tool independently
validates both dumps using the existing parser, then requires byte-for-byte
agreement and matching parsed profiles (which include the observed speed).
Differences return nonzero and no success summary. Only a successful pair
prints the configuration, interface, and endpoint addresses, directions and
packet sizes. Strict rejection of an unfamiliar layout means "not supported
by this prototype", not "the stick is broken".

Matching descriptors identify a repeatable layout, but do not prove command
or data endpoint roles, storage type, firmware initialization, or RF behavior.
The [E1 board photographs][fcc] include variants with and without a discrete
EEPROM; leave the actual storage source unknown. Compare the captured layout
against the existing transmit route profiles and review a separate observable
firmware-ready step before considering passive survey. Do not bypass any
provider or retirement checks to get past a capture refusal.

[linux-id]: https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/usb_intf.c#L89-L111
[dlink]: https://support.dlink.com/resource/products/DWA-130/REVE/
[fcc]: https://fccid.io/KA2WA130E1

## Observed E1 profile, 2026-12-04

The same physical adapter was captured twice on a Windows 11 bench, with
an owner-confirmed physical replug in the same port and no WLAN function
driver bound. The 18-byte device and 46-byte configuration descriptors
matched byte for byte. Offline `inspect usb-compare` at `e9dac8746ba5`
accepted the pair:

| Field | Observed |
|---|---|
| USB identity / release | `07d1:3300` / `bcdDevice 0x0200` |
| Speed / configuration / interface | High / 1 / 0 (vendor-specific subclass and protocol `ff/ff`) |
| Bulk IN | `83`, 512-byte max packet |
| Bulk OUT | `04`, `06`, `0d`, 512-byte max packet each |
| Device descriptor SHA-256 | `d9de49178367a094bfd26c0666d4cbe90eff3f73e92b5c07c370cff05927ce46` |
| Configuration descriptor SHA-256 | `c764d80b555d4ce0f44f67046037119c29d61f9aaa4d7124e15403eb03020869` |

This matches the endpoint addresses and sizes in the four-pipe TX reference
profile. It does not prove that endpoint `06` carries best-effort TX on this
unit. No firmware was loaded, no radio operation was attempted, and no
DynaBook state was changed. Raw dumps and host topology are not published.

Next: use this profile during review of the USB provider and a separate
firmware-ready test. Pin the artifact and blob, require a bounded positive
ready indication, and fail without publishing a packet driver if readiness or
cleanup is uncertain. Review passive survey separately after that gate.
