# DWA-130 E1: descriptor-only capture and replay

**Status:** host replay ready; physical descriptors not yet collected.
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
