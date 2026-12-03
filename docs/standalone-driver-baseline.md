# Ferric Drivers implementation baseline

Companion to the [standalone driver specification](standalone-driver-spec.md). Snapshot checked **2026-12-03**. A commit pin identifies reviewed input for planning; it does **not** authorize hardware staging or make a draft a release.

## Source of truth and build entry points

| Slice | Pinned source | Build from that checkout | Runtime or unresolved dependency |
| --- | --- | --- | --- |
| Existing driver baseline | [main `48ee948`](https://github.com/kevsthabest/ferric-drivers/tree/48ee94852c887ce827f42476c5a439b091d9f3b8) | See [current build index](BUILDING.md). | Integrated Ferric remains the reference fallback. No profile changes. |
| Broker and CardBus | [PR #7 `6e615cf`](https://github.com/kevsthabest/ferric-drivers/commit/6e615cf0cc7fb963db450f21388142395ff51680) | `sh scripts/build-cardbus.sh` → FRES, CARDBUS, CBSTART, CBSTOP | Use this FRES build only for the CardBus-only test. No ATH5K client in this slice. |
| Ethernet | [PR #10 `1088114`](https://github.com/kevsthabest/ferric-drivers/commit/1088114f317192099511ac9e9a58450ea9ff661c) | `sh scripts/build-ethernet.sh` → FRES, I8255X, ETHINIT, NTEST | Stacked on #7. The four-file build does not build or load FERRIC. For a combined Ethernet/CardBus candidate, use only FRES.JLM from this same build as I8255X.JLM. |
| PMU | [PR #8 `e03bf04`](https://github.com/kevsthabest/ferric-drivers/commit/e03bf04acba763cbee5ffdaadaea3397f5a77c1e) | `sh crates/ferric-pmu/build.sh`; build the core separately only to check legacy fallback. | PMU already runs standalone; #8 shares its hardware source with the integrated path. Do not load both PMU paths as live owners. |
| Audio preparation | [PR #9 `217cadd`](https://github.com/kevsthabest/ferric-drivers/commit/217caddde6454a6f4a72380c94724f0ccf3636a1) | `sh crates/ferric-audprep/build.sh` for the helper; use the [pinned VSBHDA bundle recipe](https://github.com/kevsthabest/ferric-drivers/blob/217caddde6454a6f4a72380c94724f0ccf3636a1/drivers/vsbhda/README.md) for a usable install. | AUDPREP + ALI5451.DRV + VSBHDA; matching Jemm/QPIEMU and HDPMI32i for that profile. AUDPREP and FERRIC are mutually exclusive. |
| Built-in SD and VBE | [main `48ee948`](https://github.com/kevsthabest/ferric-drivers/tree/48ee94852c887ce827f42476c5a439b091d9f3b8) | `sh crates/ferric-sd/build.sh`; `sh crates/ferric-vbe/build.sh`; `sh crates/cbprobe/build.sh` for DOS utilities. | These JLMs already run under Jemm without the core. SD is raw read-only; VBE portability depends on the advertised capabilities. |
| Filesystems and USB | [main `48ee948`](https://github.com/kevsthabest/ferric-drivers/tree/48ee94852c887ce827f42476c5a439b091d9f3b8) | `sh crates/ferric-exfat/build.sh`; `sh crates/ferric-ntfs/build.sh`; core build for USB only. | The filesystem binaries are separate, but the current block ABI looks up FD01. Standalone USB and standalone block discovery are not implemented. |
| ATH5K candidate | [Stage I `bb6aab5`](https://github.com/kevsthabest/ferric-drivers/tree/bb6aab58a8a7b93ae9e09897f2091a19c402f2c1) | Use the Stage I branch recipes as source material, not the narrow #7/#10 build. | Bring up as a separate review after CardBus. Keep C4.12 physical qualification separate and pinned. |

At this snapshot, PRs #7–#10 are open drafts, not merged or released. Review #7 before landing the Ethernet delta in #10; after #7 lands, retarget or rebase #10 and rerun the combined build and ownership checks. Review #8 and #9 separately. When combining slices, explicitly verify that the integrated loader still contains each refusal guard: FD08, FD09 and FD0B. Refresh the pins and check DDB allocations before a release.

## First no-core handoff

1. **Ethernet-only acceptance:** Rebuild #10 and rerun its scratch QEMU test using the documented FreeDOS floppy and pinned Jemm. The required DOS files are FRES.JLM, I8255X.JLM, ETHINIT.COM, and the optional diagnostic client NTEST.COM. No FERRIC image is required for the test. An ARP pass establishes a working transmit/receive path in QEMU, not DHCP, FTP, or physical shared IRQ behavior.
2. **Disposable FerricDOS image:** After review, import named files by digest and record the source repo, commit and archive/CI evidence. Add an opt-in profile that loads only Jemm + FRES + I8255X, runs ETHINIT, and exposes the existing packet-driver interface to DOS clients. Leave all default media and the live DynaBook profile unchanged.
3. **Reference hardware and second board:** On approved test media, verify DHCP, small and sustained bidirectional checksummed transfers, and stop/unload or documented refusal. Test VSBHDA on its own first; qualify shared audio/Ethernet IRQ behavior separately. For wider support, qualify a second board with a supported device ID and record its exact revision, subsystem and configuration. Do not carry DynaBook PCI settings over to the second board.
4. **Storage and input:** Prototype standalone USB host and a selectable block provider in QEMU; prove sector reads with no FD01 DDB loaded. Migrate filesystem and DOS disk clients next, then USB HID and a core-free mouse adapter. Add disposable writes, media-generation changes, hotplug and shutdown before advertising read/write support.

## Implementation backlog and exit checks

| Work item | Start after | Exit check |
| --- | --- | --- |
| Registry and package manifests | Spec review | Detect module/DDB collisions across the active branches; every package has an auditable dependency closure and no-core install steps. |
| Stable USB host/class contract | Inventory the bundled OHCI/EHCI, hub and class entry points | Fake host can enumerate a hub and attach storage/HID independently; companion ownership and cancellation have explicit owners. |
| Standalone block discovery | Host/class transport contract or mock block provider | DOS selects a device explicitly; NTFS read-only and exFAT supported operations work without FD01. Stale media handles fail, and the legacy fallback still works separately. |
| Standalone mouse adapter | Input event contract | PS/2-only and USB-only profiles each work with documented DOS and DPMI clients; only the adapter owns INT 33h. |
| Physical coverage | Approved controller workflow and disposable profile | Record before/after state, supported operations and stop behavior for each device/board pair. Keep no-device, emulator, and physical results distinct. |
| No-core release candidate | Driver and feature acceptance on selected targets | Reproducible image boot and real-client tests for the promised profiles without FERRIC. Leave the bundled profile available; retirement is a separate decision. |

### Preserve the existing evidence

PR #7’s timer/retained-session results used synthetic hardware callbacks. PR #8’s QEMU test reached the no-M7101 path in both modules. PR #9 verified provider selection and no-device behavior; it did not play audio. PR #10 exchanged packets with QEMU’s own isolated gateway and exercised FRES dependency release. None of these results supersede the physical [support matrix](hardware/SUPPORT-MATRIX-EXCERPT.md) or qualify the physical path by themselves.
