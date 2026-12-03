# Ferric Drivers: standalone module and hardware portability specification

**Status:** Complete for implementation planning; awaiting repository review. **Scope:** Ferric Drivers first; FerricDOS integration follows only after a module qualifies.

The [implementation baseline](standalone-driver-baseline.md) pins the current repository work, build entry points, review order, and engineering work still needed. This spec sets the target; it does not mark code drafts or hardware qualification complete.

## 1. Goal

A DOS user with a supported controller should be able to install just the driver and features they need, using their own DOS setup and **without loading `FERRIC.JLM`** or using a FerricDOS image. A user with an Intel Ethernet controller should not have to load Ferric audio, Wi-Fi, or storage. Separate features, such as USB storage, USB input, or Sound Blaster emulation, should be optional where they can safely share a hardware provider.

**Success looks like this:**

- Each hardware driver has its own build, install instructions, compatibility list, and tests. An optional feature can be omitted without disabling the underlying controller.
- Applications keep using the DOS interfaces they already know: packet driver, block device, mouse, and audio interfaces as applicable.
- The first supported configuration may be one machine or board. Broader support requires evidence from additional hardware, not just matching PCI IDs.
- The owner’s working DynaBook boot profile remains untouched. A new no-core profile is a separate, reversible option. Existing bundled paths stay available during migration.

This is not a promise to support every revision of a chipset, every DOS kernel, or every competing memory manager. The initial runtime is FreeDOS or a separately verified compatible DOS, JemmEx/Jemm386 with JLOAD, and HDPMI32i only where the module or client requires it.

## 2. Module model

| Layer | Owns | Rules |
| --- | --- | --- |
| DOS and Jemm | Boot, DOS API, JLM loading | Use documented runtime prerequisites. Do not require a FerricDOS image. |
| Resource broker, e.g. `FRES.JLM` | Claims among cooperating modules for PCI functions, address ranges, and exclusive vectors | Load it only for modules declaring it. It cannot safely arbitrate unrelated TSRs or prove a device has stopped DMA. |
| Hardware provider | Discovery, validated config, device state, interrupt handling, DMA, and shutdown | One hardware owner per controller or coordinated controller group. Explicit start after probe, not automatic activation on load. |
| Feature or class module | One capability above a provider, such as a USB mass-storage transport, redirector, or emulation layer | Consume a versioned interface. Do not reach into another module’s hardware state or install a second owner. |
| DOS adapter/client | Stable legacy-facing APIs and CLI tools | Keep the existing interface where practical. Test discovery and calls through a real DOS client. Compatibility shims are optional and replaceable. |

A reusable Rust crate is not by itself a standalone module. The deliverable is a loadable artifact with a documented dependency graph and lifecycle. Keep OHCI/EHCI companion ownership together until there is an explicit port-handoff contract; do not split that controller group merely to produce more files. USB classes can still be selected independently. Likewise, one packet-driver interrupt vector must have one published owner; Ethernet and Wi-Fi must either use distinct configured vectors where supported or register behind a single opt-in adapter.

## 3. Module inventory and migration order

Names and IDs are existing artifacts or draft allocations unless marked *proposed*. Draft PRs and emulated passes are not released hardware support. Before adding an ID, check the registry against open branches as well as `main`.

| Capability | Planned standalone boundary | Current evidence and next gate |
| --- | --- | --- |
| Resource ownership | `FRES.JLM` (FD07) | [Draft #7](https://github.com/kevsthabest/ferric-drivers/pull/7). Keep resource and ownership policy small. Test dependencies, conflicts and release with multiple providers. |
| Intel 8255x Ethernet | `I8255X.JLM` (FD08) + packet client | [Draft #10](https://github.com/kevsthabest/ferric-drivers/pull/10), stacked on #7. Standalone ARP, reload and shared-broker checks passed in QEMU. Next: DHCP, checksummed data transfers, IRQ sharing, and teardown on an approved physical profile. |
| CardBus | `CARDBUS.JLM` (FD09) | [Draft #7](https://github.com/kevsthabest/ferric-drivers/pull/7). Loader and synthetic IRQ/cleanup tests passed. Physical C4.12 uses a separate pinned test order; emulator results do not qualify socket power or forwarding. |
| Atheros Wi-Fi | Stage I `ATH5K.JLM` (FD0A), consuming the CardBus interface where applicable | Separate port after the CardBus contract holds. Separate scan, association, packet data, disconnect, and DMA qualification. Do not install a competing packet stub by default. |
| ALi M5451 audio | `AUDPREP.JLM` (FD0B) + optional VSBHDA backend; separate native playback/emulation path as needed | [Draft #9](https://github.com/kevsthabest/ferric-drivers/pull/9). VSBHDA provider selection tested in QEMU; codec output and live IRQ pacing not qualified for this split. Sound Blaster/OPL/MIDI/SoundFont are optional, not requirements for a codec provider. |
| USB host | *Proposed* host module with OHCI/EHCI companion routing behind one owner | Legacy Ferric hardware results exist. Define the host/class interface first, then port controllers and test high/full/low-speed routing, BIOS handoff, hubs, hotplug and shutdown. No tethering or xHCI support implied. Preserve OHCI/USBDDOS GPL-2.0-only provenance. |
| USB storage and input | *Proposed* mass-storage and HID modules, with optional DOS block/eject and keyboard/mouse adapters | Each class loads only when selected. Preserve `USBDRV.SYS` use cases and `INT 33h` behavior for real-mode and supported DPMI programs. Keep a PS/2 input path usable without USB. |
| Filesystems | Existing `EXFAT.JLM` (FD02) and `NTFS.JLM` (FD03), plus optional redirector/client | Separate binaries still use the core block table. Migrate to a discoverable standalone block provider and keep legacy client compatibility where possible. Preserve NTFS read-only behavior and document the exFAT redirector’s DOS-kernel constraints. |
| Display | Existing `VBE.JLM` (FD04), with software fallback and optional chipset acceleration | Document its actual runtime dependencies. Qualify generic VBE separately from Trident acceleration; capability mismatch must not select unsafe acceleration. |
| Power and built-in SD | Existing `PMU.JLM` (FD05) and `TOSHSD.JLM` (FD06) | [PMU shared source draft #8](https://github.com/kevsthabest/ferric-drivers/pull/8). Confirm recognized layouts per board. SD remains read-only; controller detection is not an inserted-card sector-read pass. |
| Remaining resident features | Optional adapters for PS/2 input, diagnostics and crash logging where needed | Inventory resident verbs and hooks before removal. DOS/BIOS features that already work alone do not need another resident module. |

**Order:** Integrate FRES and the narrow Ethernet slice; qualify CardBus/ATH5K and audio as independent tracks; make USB host/class and storage/input contracts the next major software milestones. Reuse the existing PMU, SD, VBE and filesystem modules rather than duplicating them. Audio plus Ethernet on the physical shared IRQ is its own gate, not a consequence of separate tests passing.

## 4. Portability contract

1. **Match the actual device.** Report bus and function, vendor/device ID or class, revision, subsystem, and requirements for firmware, resources, and IRQ routing. A family-level match permits a read-only probe; it does not automatically permit driver activation. USB class drivers match descriptors and required capabilities, not a marketing name.
2. **Keep board policy separate.** Put DynaBook-only assumptions such as CardBus apertures, southbridge IRQ routing, amplifier quirks, and reserved resources in explicitly matched profiles. A different machine may reuse the protocol code without inheriting those settings. Prefer firmware-assigned resources; do not copy BAR addresses, IRQs or voltages from the reference laptop.
3. **Fail before writing when unsure.** Unknown revisions, missing dependencies, unavailable resources, occupied vectors, or unverifiable routing must yield a useful diagnostic instead of guessing. Experimental overrides are opt-in, tied to a reviewed board profile, and not part of a supported install.
4. **Prove portability separately.** Publish evidence per module version, device revision, motherboard/BIOS, DOS/Jemm versions and tested features. Use distinct labels: **build tested**, **emulator verified**, **physical partial**, **physical verified**, **unsupported**. Promote a chipset family claim only after the applicable cases pass on at least two distinct physical systems or board designs. If only one was tested, name it.

### Interface work that unlocks a no-core profile

- **Block storage:** Inventory current FD01 consumers before changing discovery: exFAT, NTFS, filesystem detection, and the DOS USB block client. Keep the current six-service ABI available during migration. Define a new provider interface that enumerates devices, opens a selected medium, reports geometry and read-only capability, reads/writes/flushes, and reports media changes. Handles are scoped to an open device and a media generation, so removing or replacing a USB stick cannot redirect writes to a different disk. Do not use a global “first USB drive” as the new API. The legacy FD01 shim may select a single device explicitly for old clients; it is not required by the standalone path.
- **Network:** Keep the Crynwr real-mode contract and the Ethernet module’s current INT 60h default. Define packet-owner selection before testing Ethernet and ATH5K together. First milestone: one active publisher with documented switch and teardown behavior. Multiple concurrent adapters and any DPMI support are separate acceptance items.
- **Input:** Separate host/HID event production from the DOS mouse adapter. The adapter owns INT 33h and its supported DPMI callbacks. PS/2 and USB HID can feed it without installing two mouse owners; the no-USB fallback stays testable.
- **Audio:** Keep setup, audio transport, and emulation separate. The current standalone setup intentionally excludes the integrated core at load time and remains resident once setup may have modified hardware. Do not claim live audio switching or take away the existing VSBHDA/Ferric fallback until a tested ownership and shutdown contract exists.

## 5. ABI, lifecycle and packaging

- **ABI:** Keep a registry of module IDs, owners, service numbers, versions and lifecycle requirements. Consumers negotiate an ABI major version, size and capabilities before use; minor revisions add optional functionality without repurposing existing entries. Specify register preservation, buffer lengths and ownership, address limits, and calling context. Fail on mismatches.
- **Lifecycle:** Detect → validate → claim → explicitly start → serve → stop/drain → release. Stop accepting new requests before shutdown. Confirm DMA and interrupt activity are quiescent before releasing memory or hooks. If that cannot be established, retain claims, refuse unload/retry, and report the supported recovery path. Do not unload a dependency with live clients. A reboot-only recovery path is allowed for an explicitly documented early candidate, not advertised as hot-unload.
- **Package:** Publish a per-module archive with JLM and required clients, versioned manifest, exact dependencies and load order, supported hardware, install/uninstall notes, known conflicts, license/third-party notices and source links. Include build revision, toolchain, artifact and per-file SHA-256 values. Mark optional features separately so a package can be installed without the rest of the suite.
- **Two integration tracks:** Ferric Drivers owns source, standalone builds and portable releases. FerricDOS imports pinned, approved packages into a disposable image and supplies the boot menu and applications. Avoid diverging private driver forks. Never make the development profile the default as part of a driver PR.

### Minimum manifest fields (proposed)

| Field | Meaning |
| --- | --- |
| `module_id`, `release_version`, `abi` | Stable module identity, package version and service ABI. |
| `required`, `optional`, `conflicts` | Versioned dependencies, selectable features and known incompatible owners. The required dependency closure must not include `FERRIC.JLM`. |
| `matches`, `verified_targets` | Probe selectors separate from exact verified board/device revisions and supported feature sets. A selector is not a support promise. |
| `runtime`, `load_order`, `recovery` | DOS/Jemm/DPMI versions as applicable, start/stop steps, and unload or reboot policy. |
| `source_commit`, `build_recipe`, `artifacts`, `licenses`, `evidence` | Rebuild reference, named artifacts and hashes, provenance, and links to sanitized test results. |

Do not require an installer to consume this format in the first increment. A human-readable install path on stock DOS is the first deliverable; package tooling can automate it later.

## 6. Required acceptance

| Gate | Evidence required |
| --- | --- |
| Build | Pinned toolchain; host tests; target link and i386 purity; relevant read/write guardrails; two equivalent release builds; license and manifest check. |
| DOS/emulator | Boot with no `FERRIC.JLM`; exercise a real client, missing device/dependency, incompatible ABI, duplicate owner, failure cleanup, and unload or documented refusal. Emulated success qualifies only that device model or fixture. |
| Physical reference machine | Approved disposable profile, pinned source/artifact, before/after capture, real use, and recovery/cleanup evidence. Network: DHCP and bidirectional checksummed transfers. Audio: sustained playback on actual IRQ. Storage: verified reads, flush/eject; write tests only on disposable media where writes are supported. |
| Second hardware target | Repeat relevant physical tests on a different board or system before claiming the wider chipset family. Record partial results instead of generalizing. |
| No-core image | Demo independently selectable profiles. Networking, input, audio and storage each work with their declared dependencies; verify combinations where they share IRQ or controller resources. Keep the known-good profile available and unchanged. |

Follow [hardware qualification rules](../AGENTS.md) for the DynaBook. Only use the approved controller workflow for automated hardware runs, with exact source commit, CI run, artifact ID and hashes, reviewed test adapter, baseline, stop conditions and recovery evidence. Do not stage if preflight fails, force-unload after uncertain cleanup, or auto-retry a hardlock. Never publish raw machine captures with serials, station MAC addresses, LAN details, or credentials.

**Definition of done:** A new user with a documented supported device can identify the right archive, install it on a supported DOS/Jemm setup, use the feature through its real client, and recover using the package instructions, all without `FERRIC.JLM`. Removing `FERRIC.JLM` from legacy profiles is a separate decision after parity is demonstrated.

### Related repository references

[Driver index](../README.md) · [Current core interfaces](drivers/core.md) · [Hardware support matrix](hardware/SUPPORT-MATRIX-EXCERPT.md) · [Licenses and provenance](../NOTICES.md)
