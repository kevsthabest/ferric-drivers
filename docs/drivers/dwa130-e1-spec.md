# DWA-130 E1: standalone USB Wi-Fi driver specification

Status: **draft for implementation review**, 2026-12-04. No code, firmware,
deployment, or hardware test is part of this change.

## Target and non-goals

Support one D-Link DWA-130 **hardware revision E1** on FreeDOS/Jemm on
the Toshiba DynaBook SS 2000M. Bind only the expected USB ID
`07d1:3300` once observed on the owner's unit, and require the captured
interface and endpoint layout. The target is in the Realtek RTL8191SU /
RTL8712U driver family. The label's “FW 5.10” is not a runtime firmware
identity: [D-Link lists a Rev E driver package numbered 5.10][dlink]; the
[Linux 6.12 device table][ids] binds the ID and its [loader][loader]
requests `rtlwifi/rtl8712u.bin`.

First usable release: opt-in 2.4 GHz infrastructure WPA2-Personal /
AES-CCMP and an Ethernet-compatible DOS packet interface usable by an
unmodified mTCP client. Do not attempt other DWA-130 revisions, WPA3-only
or enterprise networks, WPS, AP mode, roaming, monitor/injection modes,
or speed tuning in v1. Do not require Linux or Windows on the DynaBook.
No CardBus changes, ATH5K dependencies, Gate D/DMA changes, or edits to
the working boot profile. A new transport is not evidence that it will
beat the existing AGENTD transfer rate.

## Architecture and integration

| Layer | Scope |
|---|---|
| Shared USB host provider | Own OHCI/EHCI controllers and descriptor lifetimes. Discover devices and provide a versioned, per-interface lease for control/bulk IN and OUT, cancel/drain and detach notification. Supply bounded transfer sizes, timeouts and explicit completion status. |
| Realtek protocol core | Host-testable Rust without an OS runtime. Parse firmware/descriptor data and RX records and implement the adapter-specific startup, event and data state machines behind a transport interface. No PCI, DOS, or network-client dependencies. |
| Resident Wi-Fi module | Separate loadable JLM. Acquire the interface lease before device commands; refuse missing/incompatible providers or ownership conflicts. Own only the Wi-Fi adapter, not controller registers, interrupt routing or mass storage. Export capabilities and status via a reviewed ABI, with no new DDB ID reserved implicitly. |
| DOS client and packet facade | Foreground probe first; then scan/connect/status/disconnect controls and the existing Ethernet-compatible packet-driver ABI. Publish the packet-driver service only after explicit enable; report link down until WPA2 completes. Refuse occupied packet vectors and concurrent packet ownership rather than replacing another driver. Keep DHCP and file transfer in the client. |

[The existing USB stack](usb.md) proves OHCI HID/storage and EHCI
USB 2.0 storage on this bench. It does **not** prove a generic interface
lease, correct vendor-specific endpoint handling, or Wi-Fi I/O.
[Stage I][stage] lists independent USB providers as planned. The first
implementation task is therefore an **offline transport audit**: map
production control/bulk paths, endpoint addressing, timeouts, detach
and ownership; write the fake-transport contract and tests. If the public
transport is missing, make the smallest reusable provider change first,
not a second controller implementation inside the Wi-Fi driver. An
existing integrated diagnostic backend may help characterize transport
later, but the standalone acceptance path must boot without loading
`FERRIC.JLM`. Do not alter its existing ABI.

Start with one adapter on a direct port and report negotiated speed.
Scope any EHCI-only support honestly; OHCI/full-speed operation is a
separate acceptance claim. Do not assume generic USB 2.0 storage success
validates the adapter. Use the provider's qualified buffer and cancellation
rules; no unreviewed change to controller bus mastering. Reject malformed
descriptors, unsupported endpoint layouts, stale attachment generations,
oversize or short transfers inconsistent with the protocol, and unexpected
firmware status. Bound each wait and queue; no unbounded retries or work
in an interrupt callback. On detach, cancel, prove no outstanding callback
or buffer use, then release; otherwise retain the lease and refuse unload.
Never reset a shared controller to recover the adapter while unrelated
devices are active.

## Reuse-first implementation rule

There is one Ferric Wi-Fi stack, with separate radio and bus adapters.
Before adding code, trace the corresponding path in ATH5K and prefer
extracting or extending the smallest hardware-neutral component. Reuse does
not mean loading `ATH5K.JLM`, CardBus, or `FERRIC.JLM` for USB Wi-Fi.

| Share across drivers | Keep private to the device |
|---|---|
| Use the existing [`wifi-core`][wifi-core] WPA2-Personal handshake, EAPOL handling, key derivation, MIC verification and key unwrap wherever host-side exchange is required. Confirm which bytes the radio delivers, and wrap them at the backend seam; do not clone the supplicant or crypto. | Realtek firmware framing and commands, scan/join events, key slot programming, and chip-specific TX/RX. Keep ATH5K management frames, radio tuning, key-cache programming, and CardBus teardown on the Atheros side. |
| Extract a thin shared DOS packet facade from the [standalone ATH5K packet API][ath-packet]. Reuse handle registration, EtherType filtering, packet conventions and callback/client lifecycle after checking the ABI against the existing Ferric frontend. Inject backend send/receive/status and memory ownership policy. | Jemm stub relocation and interrupt ownership, backend memory exclusions, hardware-specific transfer lengths, and DMA/USB retirement. Never bypass either backend's checks to make one facade fit. |
| Share the client interface and test contract: scan, join, status, disconnect; reject an occupied packet vector; verify wrong-key refusal, fresh DHCP, and checksum-verified transfer through each backend. Reuse the existing tools when their backend discovery is separable. | Raw management or data frame translation only where necessary. If Realtek supplies Ethernet frames, don't put them back through the ATH5K raw-802.11 path. |

Extract in two steps: first pin the existing behavior with tests and move
only hardware-independent code; then add the DWA adapter and rerun the same
behavior tests against both. If the existing path needs improvement, fix it
once in the shared component. Keep the deployed ATH5K path and its current
qualification unchanged until the extraction and compatibility tests are
reviewed separately. No new resident Wi-Fi core, DDB/verb renumbering, or new
packet-driver stack is required to begin. Prefer a shared library compiled
into each driver to a mandatory extra resident module unless measured needs
justify a common resident service.

## Firmware, provenance, and WPA2

Use the pinned Linux driver as a behavior reference. Review provenance
before copying or translating code; if code is derived from Linux, retain
its applicable notices and license rather than assuming the repo default.
Track code and firmware licensing separately. Before distributing any
blob, record the official [linux-firmware manifest][whence], its matching
license, a pinned revision, byte count and SHA-256. Initially load a
separately supplied, hash-verified image from the test bundle; no blob is
vendored yet. Check its format, section lengths and readiness response;
reject missing or mismatched firmware without publishing a network service.
Firmware upload is for this session only; never flash the adapter or
modify EEPROM.

Use reviewed existing WPA2/CCMP code where the adapter contract permits.
Document which side handles association, EAPOL and key installation before
implementation. Do not assume host crypto code or firmware key offload
can be used unchanged. Verify the negotiated cipher; reject downgrade and
wrong keys explicitly. Keep credentials and key material out of command
lines, fixtures and diagnostics, and clear session key buffers on disconnect.

## Milestones and acceptance

| Gate | Deliverable | Evidence to advance |
|---|---|---|
| U0: offline | Provider audit, interface lease design, mock transport, pinned firmware provenance | Host tests for ID mismatch, malformed descriptors and firmware, start/stop failures, attach generation, timeout and cancellation. Verify missing provider, no packet-driver publish and no host/controller access by the consumer. Run existing USB regressions. |
| U1: identify, boot and scan | Separate probe; explicit identity-only and scan modes | In a separately approved boot, capture actual USB ID, descriptors, speed and firmware-ready status. Identity-only must not upload firmware or transmit Wi-Fi traffic; scan initially passive and bounded. List the expected lab AP without associating; keep packet driver absent. Repeat start/stop and test unplug/replug without disrupting a mouse or scratch storage. |
| U2: one usable Wi-Fi session | WPA2-PSK/CCMP and packet-driver facade | Correct AP association and fresh DHCP with the data path confirmed as USB Wi-Fi, then ping and a small checksum-verified file round trip. Wrong key and unsupported AP leave the link down, with no wired fallback or credential logging. This qualifies only the pinned unit, software and AP conditions. |
| U3: release candidate | Recovery and sustained traffic | Reconnect after AP interruption and USB removal, reject stale handles, and exercise clean unload without disrupting USB peers. Check one sustained transfer of about 100 MiB each way with independent source/destination SHA-256; then repeat if the first round trip is clean. Log bytes, elapsed time, direction, retries/errors and first failing stage. Record the client and path so AGENTD rate is not mistaken for radio throughput. |

Physical test evidence must bind the exact source/build, image and firmware
hashes, hardware revision, device ID, transport/controller and link speed,
and sanitized stage verdicts. Use an isolated test boot and disposable
scratch files, with an independent control/recovery path. No test starts
while the integrated ATH5K transfer is active. Stop at the first unexpected
state, blocked recovery, or checksum mismatch, and preserve the working
profile. QEMU/mocks qualify the transport and failure handling only, not
the physical radio. Do not enable this in any default boot entry until the
standalone release candidate passes and integration is separately reviewed.

## Handoff

- {completed} Brocolli drafted the DWA-130 E1 scope, transport boundary and acceptance gates.
- {open} U0: audit the provider seams and pin firmware provenance. No device access needed.
- {blocked} U1 and later physical work until the current ATH5K test finishes and a separate bench run is reviewed. No runtime work is claimed by this document.

[dlink]: https://support.dlink.com/resource/products/DWA-130/REVE/
[ids]: https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/usb_intf.c
[loader]: https://github.com/torvalds/linux/blob/v6.12/drivers/staging/rtl8712/hal_init.c
[whence]: https://gitlab.com/kernel-firmware/linux-firmware/-/blob/main/WHENCE
[stage]: ../../PLANS.md
[wifi-core]: ../../crates/wifi-core/src/lib.rs
[ath-packet]: ../../crates/ferric-ath-provider/src/packet_api.rs
