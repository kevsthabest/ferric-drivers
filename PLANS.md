# Ferric Drivers — Stage I: independent driver distribution

## First standalone release: exit criteria

Target one repeatable DynaBook profile that does not load FERRIC.JLM and
has at least one qualified Wi-Fi path. See [five release gates and current blockers](docs/standalone-ath5k-go-live.md). Preserve the existing working
profile while qualifying the replacement. Keep these tracks independent:

| Track | What still has to be shown |
|---|---|
| ATH5K/CardBus | Retained memory, durable DOS evidence sink and actual bounded engine backend in a separate transfer package; independently reviewed order; exact target TX/RX and recovery. A transfer pass does not qualify posted-write drain or safe release. Keep production DMA off until that separate gate passes. |
| DWA-130 E1 | Reconcile the USB and Wi-Fi fixture branches; verify the exact adapter's identity, firmware and USB endpoint behavior; prove scan, association and traffic on the target. Keep protocol and packet-service code shared with ATH5K where applicable. |
| Shared resources and wired Ethernet | Reconcile ownership APIs and standalone i8255x; qualify independent load, failure, shutdown and repeat use under a no-core profile. |
| Storage, USB/input and audio | Review the standalone module branches, then qualify the supported hardware and dependencies without FERRIC.JLM. Keep anything unverified opt-in or out of the first release. |
| Packaging and adoption | Publish versioned binaries with supported IDs, dependencies, load order, limits and known-good rollback. Use pinned versions in a separate FerricDOS profile and check the combined boot before replacing any bundled driver. |

The wider portability goal is per-device support, not a requirement to
finish both Wi-Fi adapters or support every chipset in the first release.

Saved same-boot firmware regions can now feed the ACPI chain validator without
manual slicing. Approved range provenance, a reviewed target capture, timer
progress and watchdog delivery remain separate gates.

The host FADT parser now handles the exact 132-byte revision-2 format.
Do not treat historical evidence or parser acceptance as a qualified timer.

## Standalone DMA transfer-only test

[Reviewed transfer-only scope and updated acceptance plan](docs/cardbus-dma-functional-test.md). Host verifier started (25 Python tests, including eight synthetic map regressions). The offline DOS session core and Linux peer are implemented. Next: integrate a separate DOS resident and durable evidence, review the draft coordinator state and wire it into the fixed adapter, then pin the artifact and order. Runtime DMA remains disabled. No physical order exists; a transfer pass never qualifies release.

The read-only PXE preflight passed. The later wired Profile 8 CBPREP run
[47554040755](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7443242775)
passed the exact memory-only lane check and restored baseline; the old
artifact is consumed. No DMA memory or engines were involved.

The opt-in i386 fixture library now reserves one retained Jemm supervisor
page, treats VDMAD as translation evidence only, and verifies exact
descriptor/guard bytes against the expected layout. It has no DOS entry or
DMA start/release path. Next: pin the actual Jemm binary provenance and
physical extent, wire the readback into a separately reviewed resident and
no-mastering rehearsal, and add durable records before any transfer token.

[Independent memory-layer review](https://github.com/kevsthabest/ferric-drivers/pull/39#issuecomment-7443500827)
passed. The new source-only rehearsal wrapper checks readback of the full
page and emits a separate framed diagnostic which cannot satisfy the transfer
gate. Next: independently establish the physical region and Jemm provenance,
verify the resident and durable sink, and review the DOS session and peer
before integrating either into a real transfer path.

Exact Jemm v5.87 release binaries match the captured PCI-only preflight.
The offline explicit-mapping PTE and translation checker is ready for review.
Do not map or write a candidate frame until a separate boot-time owner can
prove its exclusive, retained reservation; the VCPI ceiling and E820 do not
prove it. Next: design that owner and its evidence for a disposable boot,
then rehearse with mastering still disabled.

The boot owner now assembles as a separate DOS program using the public
VCPI interrupt; the private VMM-pointer implementation and duplicate
fixture allocation path are removed. The boot owner and the memory
rehearsal are distinct. Next: build and test a loadable rehearsal resident
and verify the trusted owner-first evidence path before any hardware run.

The separate MEMREH resident now passes the 4 KiB no-mastering QEMU
readback with stock Jemm v5.87. It tightens only its exact non-present
reserved entry, and the supervisor and physical-address checks remain
in force. Replay and detach were refused. The target DOS client and binary owner-first evidence gate also passed QEMU.
[Memory rehearsal coordinator contract](docs/memory-rehearsal-coordinator.md).
[Source CI run 47564510163](https://github.com/kevsthabest/ferric-drivers/actions/runs/47564510163)
published artifact 15951895637. Luna [reported a hardware memory-only pass](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7445316785)
on wired Option 8: full-page readback and stable supervisor-only mapping,
with DMA off. The artifact was consumed. The interlock stays held pending
verified cold recovery; the report explicitly leaves the formal fixed-adapter review outstanding.
Treat this as diagnostic evidence, not formal qualification. The owner has
confirmed a power cycle; coordinator recovery verification is separate.
Do not dispatch or repeat this order.

The offline one-shot transfer runner now checks the preparation and writes
ordered checkpoints around mastering, RX arming, TX submission and stop.
Fake-platform tests verify failure stops further operations, replay refusal
and bounded waits even if the clock stalls. This is not a DOS binary:
the real shared-engine, retained-page, timer and durable-storage backends
still have to be connected and exercised before building a target package.

The offline runner now emits fixed FDC1 records bound to the boot, run
and expected preparation digest. The host validates an independently
obtained digest, exactly ten ordered records and bounded monotonic ticks.
This only validates recorded bytes; the DOS durable sink, peer receipt
and verified cold recovery remain separate requirements.

The isolated DOS file-fed writer now exercises exclusive creation, per-record
writes and DOS commits, replay, malformed length, full media and a simulated
commit refusal in QEMU. The host validator distinguishes complete readback
from preserved partial evidence. Next: connect the tested storage behavior
to the dedicated DOS transfer backend and confirm recovery requirements
independently. No real storage or radio operation was attempted.

The transfer runner now enforces the scratch-write protocol against
abstract file operations. A create, short write, commit or close failure
cannot produce a successful result, and no I/O is retried after a fault.
The real DOS foreground adapter still has to bind these operations to
the designated scratch volume without DOS reentry. Qualification must
require successful terminal status as well as validated bytes.

The separate pure foreground mailbox now models one pending checkpoint,
exact one-shot acknowledgement and refusal after mismatch, replay or
deadline. A separate synthetic DOS client/resident pair now exercises that boundary
in network-free QEMU with stock Jemm v5.87. The foreground owns disk
operations; the resident calls the actual mailbox and does no DOS I/O.
Exact log readback and replay, wrong echo, missing echo and wrapped caller
buffer refusals passed. No artifact from this smoke is published.

The transfer fixture now uses one resumable sequencer for both the offline
synchronous mock and the future split foreground path. Every checkpoint parks
until the exact echo, acknowledgement makes no engine calls, and each poll
yields after one observation. The final stop is recorded as local
completion only after the final echo; it still requires independent peer
evidence and cold recovery. In the network-free DOS foreground rehearsal,
the real sequencer now drives a simulated engine. The DOS client validates
boot/run/map against independent pins before writing or returning the echo.
The VM checks the exact operation count even on rejected runs, and verifies
that a complete log with a wrong final echo cannot pass. The two poll waits
return control to DOS and do not add checkpoint records.

The fixture now has an offline pre-mastering admission comparison,
including independent ownership, descriptor guards, live PCI path and both
memory-only commands, and effective memory policy. It refuses missing or
changed evidence. [See the current evidence and remaining collector work](docs/cardbus-dma-functional-test.md#revalidation-immediately-before-mastering).
The offline watchdog now rejects when a separate progress clock expires
while the engine clock is frozen and DOS is absent. It makes no engine
calls and leaves recovery pending. Next: build the read-only live collector
and prove timer provenance, service delivery and retaining recovery before
wiring any mastering path. Neither model is target evidence.

For the next test, finish and exercise the separate transfer-only package
offline, including refusal before device activation when prerequisites
or evidence logging are missing. Require a new pinned CI artifact, reviewed
fixed adapter and order, and verified recovery before any hardware dispatch.
Do not reuse the memory rehearsal artifact or its physical page address.
Keep production DMA disabled; a successful transfer is not drain qualification.

## Gate D: offline shutdown evidence

Separate [engine idle, isolation and posted-write completion](docs/cardbus-dma-shutdown.md).
Shared ATH5K engine checks now distinguish TX disabled from TX empty.
Keep DMA disabled until a revision-specific completion witness is
reviewed. No physical test order is authorized by this plan.

## C4.11 independent investigation — 2026-12-01

Independent re-derivation (Luna) confirmed the permitted contrast space was exhausted — then a documentation review against the ToPIC97 Register Spec in ferric-dos docs/hardware found the answer the campaign lacked: the spec's bridge Command D2 definition makes the bridge's Bus Master bit the gate for acting as a master on the CardBus, so bridge command 2 (MEM only) cannot forward host memory reads to the card at all. That explains config-OK / socket-OK / child-all-ones with valid PTEs, and the Intel 21154 citation in the root-cause doc is the wrong reference for this silicon. Revised C4.11 candidate, pending the owner's ruling: bridge command 2→6 (child stays 2, no DMA, slot 0 only, snapshot-restored); spec prediction is SREV 0x78. Also resolved in the same review: socket-state D3 means "power supply balanced" on ToPIC (the 829/820 delta is not a fault signal), ExCA GBLCTL has no forwarding function (contrast withdrawn), the M1644 0x58 baseline bit is identified by the ALi M1541 sibling datasheet as the F4000–F7FFF shadow write enable (inference, labelled), and the AR5212 register datasheet is publicly available and vendor-confirms SREV answers in sleep mode. See handoff, 2026-12-01 sections.

C4.12 update (2026-12-01, owner's "proceed"): the candidate is implemented — reassert_memory_window asserts bridge command 6 (idempotent entry 2 or 6), the provider's Gate C decode check expects bridge 6 / child 2, and the Gate C mastering rule in docs/wireless-qualification.md is corrected to match the specification. Coordinator order c412 follows; the physical verdict lands in the handoff when the run completes. Physical run 46776035785 (2026-12-01 evening) stopped at the profile phase — the machine was in profile 1, no hardware touched — and the run is PARKED at the owner's word: profile 5's wired bring-up (E100PKT at 0x60) failed twice that evening, including with 5?STACKS=64,512 restored. See the handoff's C4.12 run section for the full record, the CONFIG.SYS state left on the machine, and the owner's new-menu-option direction.

## C4.11 preactivation gate

Run 46447590154 stopped before resident loads because host bridge 00:00.00/58 differed from the prior baseline. Read-only run 46448553760 observed 00003000 in six samples against reference 00001000. No interlock was created and no CardBus activation occurred. See handoff for artifacts and SHA-256.

## C4.11 physical preactivation refusal — 2026-11-30

Driver CI 46446559266 green at 251d87535faca7f5a2013aeaee8d4c029bfe5369, artifact 15392156858 (252696 bytes, SHA256 c1d716a2fccb5b9d19deb076effd1185f72f3b7ac5bbd835a5fbae3b767bfd03); exact eight binary hashes are pinned in controller hardware/orders/c411.json. Controller run 46447590154, job 141949052428, head beeb8414bb6668dc55e719285b8b5458d642a1eb: offline tests and artifact verification passed. Physical profile, staging and CBPRE completed; PCIPRE refused with `Unexpected residual PCI changes: 00:00.00/58`. Evidence artifact 15393275319, 3310 bytes, SHA256 b4b21c6227e4c1eb362d4072e2394f49fa40d72d3161f034d05194772e68955b. The baseline comparison precedes persistent interlock creation and first resident load in the reviewed adapter; no activation occurred. Earlier phase-7 and clean-refusal lines are offline mock output, not physical results. At that checkpoint staging cleanup and actual register values were not yet independently verified; see the newer characterization above. Do not rerun activation or change masks without resolving the observed host bridge difference. C4.10d remains last completed physical activation. No DMA, slot1 or reboot.

## ExCA preflight CI

CI 46442488744 passed at 75234b6, artifact 15390146905. See handoff for independently checked hashes and the remaining hardware gate.

## ExCA preflight

Local e73af5c adds a fail-closed baseline check for ExCA 802 and writable 816 bits, complementing the shared 81E gate. The full local driver and QEMU suites passed. Physical baseline and CI remain outstanding.

## Shared ExCA control

Local a4d15fa refuses a nonzero shared ExCA global-control byte and stops writing it. Local host, target and QEMU gates passed. Its physical initial value and ExCA 802/816 restoration remain unverified. See handoff for the hardware gate.

## EEPROM read hardening

Local commit 109e4e2 rejects an absent EEPROM data register read. Host, target and QEMU gates passed locally. Physical SREV remains unresolved.

## Physical controller available

Read-only DOS smoke 46437607749 passed. Published reset fix CI 46364344985 passed. See handoff for digests. Obtain revision-specific downstream forwarding semantics or a matched active integrated capture before another activation.

## ATH5K reset release

Local f2d71d3 passed the driver suite and seven emulator scenarios. The high DOS window fits the documented firmware PCI range. Continue comparing bridge forwarding against the integrated profile before selecting a new C4.11 hardware experiment.

## ATH5K descriptor maintenance (2026-11-30)

Local source 634256e passed the host, target and QEMU checks. Its ATH5K.JLM matches the pinned CI binary. The C4.11 investigation still needs a distinct slot-zero comparison. See the current handoff for run and artifact identifiers.

## C4.10d completed — C4.11 research gate

Physical resume run 46343551887 green, controller 5f90f828a37e2430a54652a34471409a4c1e1fe0, evidence 15343705431 (13080 bytes, SHA256 59363770a27310fc5f7814dc324645afd6ed804d02352c6815de293c06d24c31), pinned source #111 artifact15343150547. Original run46343137231 failed controller response parsing after DOS recovery succeeded; resume did not repeat activation or /R. Actual physical MAPLOCAL after Stage5 status0, VMM00570005, OHCI10, socket30000829/control30, seven valid PTEs F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617; both SREV FFFFFFFF; PCI status A2100007 04900002 04800080 02900002 unchanged; reverse cleanup/restoration verified. Offline mock output is not physical evidence. Latest source CI 46346647940 green at 88040bbd5a9acaf3b61c823e03d18f6bfb4510b2; subsequent changes since 361300e are documentation only. No new physical order: historical integrated bridge/child memory reassertion already tested; remaining mastering and both-slot differences are outside authorization. Require documented distinct slot0-only memory-safe contrast and rollback audit before C4.11; prioritize offline ToPIC100 forwarding semantics and lower aperture resource feasibility, not speculative writes or repeated delays. No reboot, DMA, or slot1 activation. MAC/EEPROM not qualified.


## C4.10b recovery checkpoint (historical; resolved by C4.10d)

C4.10b checkpoint: source #106 run46337740336 green 206af9b8706c069e4a7aea221fca678eed530d09 artifact15341051950; physical run46338202372 failed final restoration, evidence15341032700. Both SREV FFFFFFFF, seven valid PTEs, both bridges restored exactly, reverse unload exit0; southbridge 00:07.00/80 01230009->00000009 outside existing mask00100000. Read-only characterization run46338986975 green, artifact15340814952 (17258 bytes), nine samples01230009 and final01330009, all within existing tolerance; interlock explicitly retained. No proof of semantics of transient zero upper bits; do not broaden mask or infer reboot. Next review recovery and historical integrated post-power bridge window reassertion and Stage5 recovery, isolate memory-only changes with strict ownership/rollback, no slot1 activation or mastering. No activation submitted.

Resolution: the completed C4.10d resume run 46343551887 verified normal stop, reverse unload, PCI restoration and hardware restoration. The earlier recovery interlock is no longer active; see the current checkpoint at the end of this plan.

Status: ACTIVE (2026-11-27). Owner-approved direction: develop drivers here first; preserve Ferric DOS main until independently qualified releases can replace its bundled implementations.

## Baselines
- Ferric Drivers: 26bc95de71936d169937955807218333b508b11e.
- Ferric DOS: ab07302c3eb0d5f6b35a748f2e46bd68a8eecec8.
- Existing DDB IDs FD01–FD06 and client verbs remain compatible. New IDs require a registry review before assignment.
- FreeDOS/Jemm is the initial qualified host; other DOS versions are candidates, not claims.

## Execution order
| Phase | Deliverable | Status |
|---|---|---|
| I.0 | Roadmap, safety fixes, independent build/test entry point | Implemented; qualification ongoing |
| I.1 | Shared no_std PCI/MMIO/IRQ/DMA/time and device ownership interfaces | Active |
| I.2 | Independent Intel 8255x module and packet facade | QEMU qualified; physical qualification pending |
| I.3 | CardBus provider and Atheros module | C4.10d restoration verified; C4.11 offline research gate; reproducibility fix validated locally, CI pending |
| I.4 | PS/2 and USB mouse service with INT 33h ownership | Planned |
| I.5 | OHCI and EHCI providers, common USB enumeration/storage/HID | Planned |
| I.6 | Native ALi audio and optional SB/OPL/MIDI services | Planned |
| I.7 | Public release packaging and independent host qualification | Planned |
| I.8 | Opt-in Ferric DOS integration, then remove superseded bundled code | Deferred |

## Architecture and invariants
- Prefer static shared libraries for pure helpers, resident shared service only for global ownership or cross-module state. A simple driver must not need a full OS runtime.
- One authoritative implementation per device; integrated compatibility wrappers may temporarily coexist in source but not control the same hardware concurrently.
- Claim PCI BDF before writes, release only after DMA/IRQ quiescence and successful detach. Track legacy ports, PIC vectors and DMA channels separately. Reject unload with active consumers.
- Prefer firmware-assigned resources, fail closed on missing/invalid allocations until a bridge-aware allocator is qualified. Preserve BAR subpage offsets and full register spans.
- Serialize PCI CF8/CFC transactions and preserve interrupt state; shared IRQ handlers identify/ack only their sources and never call DOS from ISR.
- Maintain i386 instruction purity, bounded waits, no DOS reentrancy, and existing storage write boundaries. No new firmware writes.
- Block providers expose versioned capabilities, sector geometry, media generation, read/write/flush and explicit ownership. Filesystems must not be hard-wired to USB.
- Keep packet INT 60h and mouse INT 33h facades distinct from hardware drivers. Document dependencies and load/unload order for every module.
- Public repository must not receive private firmware captures, credentials, identifiers or unredistributable vendor sources.

## Acceptance per extraction
1. Host tests of protocol/state/error paths; target build and 386/assembly checks.
2. Module loads without FERRIC.JLM where promised; missing dependency fails cleanly.
3. Repeated init/shutdown, failed init retry, duplicate claim and unload ordering tested.
4. QEMU where device exists; physical DynaBook evidence for actual device, with exact hashes and logs.
5. Test combined profiles, conventional memory and throughput against known-good baseline. No regressions accepted without explicit owner decision.
6. Publish versioned artifacts, supported IDs, dependencies, limitations and license notices. Preserve previous known-good release.
7. Ferric DOS adopts pinned release in opt-in profile only; default remains untouched until owner accepts physical regression tests.

## Progress (2026-11-27)

- I.0: SD BAR subpage mapping, checked LBA/address arithmetic, readiness checks and standalone fail-closed allocation landed on the development branch. Integrated compatibility allocator retained. PCI configuration/power rollback on map failure is partial; mapping release and full lifecycle are still outstanding.
- I.0: independent build/host-test entry points, qualification procedure and PR CI workflow added; execution pending.
- I.0: added bidirectional FERRIC/standalone module conflict checks for Stage I builds, low-memory client-buffer bounds checks, and standalone SD page release and PCI command/power restoration. Runtime qualification remains pending.
- I.1: `ferric-hw` provides PCI address and MMIO mapping arithmetic, interrupt-preserving PCI configuration transactions for standalone PMU/SD, direct byte-width writes, and a tested exclusive resource claim-table model. The table is not yet a resident broker; global ownership, shared IRQ/DMA services and calibrated timing remain outstanding.
- CI checkpoint `211a960` passed; subsequent `caf839c` passed all host tests and six JLM builds but failed SDPROBE assembly. Fixed in `6a31ae7`; new CI required.

- CI checkpoint `3bb018b`: successful host tests and target builds. Later changes require a fresh run.
- I.1: experimental FRES.JLM (FD07) resident ownership service committed. Client integration and runtime unload tests pending.
- I.2: extracted the qualified 8255x configuration bytes into ferric-i8255x and wired the legacy core to the same source; no standalone Ethernet JLM yet.

- CI checkpoint `2c0dc50`: host tests and all seven JLM builds passed, including FRES.
- I.2: moved DMA geometry into ferric-i8255x and added checked address arithmetic tests; legacy uses the shared geometry.
- I.1: TOSHSD requires FRES v1.0 and claims its PCI device before writes; releases after shutdown and unregisters at detach. Runtime qualification pending.

- I.2: extracted Microwire EEPROM and MDI/PHY protocols into ferric-i8255x with mock-I/O tests, retaining the legacy port adapter.

- CI checkpoint `0ddac4b`: host tests and seven JLM target builds passed.
- I.2: shared RX/TX descriptor encoding, checked DMA region input, and bounded SCB command submission. Failed bring-up after DMA lock quarantines its DOS allocation until reboot rather than freeing potentially active DMA. Full teardown and retry lifecycle still pending.

- I.2: Ethernet-only DMA/ring/TX/EEPROM state moved into the shared EthernetState struct; packet registration and Wi-Fi state remain in the integrated facade. Lifecycle operations still need extraction.

- CI checkpoint `3e9acda`: host tests and seven JLM target builds passed.
- I.2: Ethernet probe identity and IRQ are independent of Wi-Fi state; validate BAR and IRQ before port access, defer enabling PCI bus mastering until DMA is locked, and disable it on failed bring-up. Physical validation pending.

- I.2: extracted controller initialization, configuration and RX ring programming into the reusable DeviceIo layer with mock DMA/SCB tests. IRQ installation, PCI ownership, DMA locks and teardown remain platform responsibilities.

- I.2: standalone I8255X.JLM (FD08) and ETHINIT.COM implemented; shared packet facade with legacy core; first target build passed at `6f25bd8` (11,776-byte JLM). Subsequent lifecycle fixes and QEMU smoke gate pending validation.

- CI `96f519d`: host tests and all eight target builds passed; QEMU harness stopped before boot because upstream source archive contains two boot.asm files. Select boot/boot.asm explicitly. No emulator result yet. Artifacts uploaded in run 46086383312.

- I.3: extracted ToPIC95 slot profile, socket decoding and 40-byte ABI into ferric-cardbus; invalid slot indices rejected. [CardBus extraction gates](docs/cardbus-extraction.md). No standalone bridge yet.

- I.3: FRES resource kinds 6/7 added for MMIO intervals and secondary bus ownership; CardBus pure layout validation covers alignment, inclusive bridge limits and occupied resource conflicts. Hardware discovery and transactional claim/rollback remain pending.

- CI checkpoint `47c2324`: all host tests and eight target builds passed; independent Ethernet QEMU positive and negative cases passed (two installs and ARP exchanges, unload/reinstall, missing broker and NIC). Physical acceptance remains pending.
- I.3: transactional four-resource lease with reverse-order rollback and consumer pinning; mock tests cover every partial acquisition and failed release retry.

- I.3: added mock-tested inactive bridge configuration snapshot, reset-asserted staging and verified restoration, with PCI status W1C protection. Not wired to physical hardware; full bridge/vendor register coverage and power sequencing pending.

- CI checkpoint `34ff59f` passed host/target and Ethernet QEMU gates. Added bounded CardBus socket power sequencing with voltage validation, reset ordering, removal/fault rollback, and explicit delay failure. Platform wiring pending.

- I.3: experimental CARDBUS.JLM FD09 resident discovery adapter and versioned service table added. Activation deliberately refused until firmware resource audit and hardware lifecycle wiring are complete. CI pending.

- CI `d0d44ea`: discovery-only CARDBUS build, host tests and Ethernet QEMU passed. Added shared transaction coordinator for claims/config/map/power/rollback and reverse integrated-core FD09 conflict guard. Hardware activation still disabled.

- CI `da55904`: successful host, target and Ethernet QEMU checks. I.3 resident adapter now links PCI/MMIO/FRES/PIT platform implementation and transaction coordinator; activation entry is intentionally not exported pending an actual firmware-resource audit. Consumer and shutdown paths wired to session state.

- CI `f8c9804` passed. I.3 read-only PCI audit checks known host identity, bridge boot configuration, bus conflicts and visible BAR/window overlaps. Firmware resource authorization remains required; activation still unexported.

- CI `980afef` passed host/target and Ethernet QEMU. CardBus now models the captured unassigned-but-enabled DynaBook bridge with explicit profile capture, disables decoding before reprogramming, and permits PWRCYCLE to clear after confirmed stabilization/reset release. Added regression tests. Activation remains unexported.

- I.3: shared AR2413 child enumeration and reversible memory-only PCI configuration; refuses unsupported/active cards and keeps DMA disabled. Resident child claim and handoff wiring pending.

- CI `670fc4c` passed. Added resident AR2413 child BDF lease, memory-only config, query and teardown integration; consumer FD0A borrows claimed child. Activation remains unexported; DMA and removal recovery pending.

- CI `48a8e0c` passed. I.3 Atheros extraction begins with shared pure EEPROM/RF/descriptor/CCMP helpers; integrated code re-exports them. Standalone hardware backend remains pending.

- I.3: fixed CI dead-code failure from stale bitswap helper; extracted wake/reset/EEPROM register transactions behind shared RegisterIo, with timeout and absent-hardware tests. Target CI pending.

- I.3: shared AR2413 DMA geometry and RX ring descriptor generation. Fixed host/target CI discrepancy by exposing test-only constants from shared crate and importing only under cfg(test). Combined CI pending.

- CI `989331f` passed. Shared bounded RX/TX stop and idle controls; legacy TX timeout preserves descriptor pointer on uncertain stop. DMA release/PCI isolation and standalone connection lifecycle remain pending.

## Immediate backlog
- Ethernet: QEMU passed; qualify physical hardware before release.
- I.3: current extraction and local gates are complete; physical CardBus/ATH5K qualification still needs a distinct evidence-backed contrast and exact CI artifact, with the DMA gate closed.
- SD: run regression tests for BAR mapping, partial initialization and CMD16 failure; validate inserted-card reads, removal and mapping/resource release.
- PMU: distinguish verified throttling from unverified battery/backlight; validate register access against hardware evidence.
- Validate temporary standalone PMU/SD exclusion in both load orders; replace whole-module exclusion with per-device ownership in I.1.
- Execute remaining standalone runtime and physical acceptance matrix. Existing purity checks are not runtime qualification.
- Investigate PCI allocator and calibrated timing before broad hardware claims.

### I.3 integration checkpoint

- Resident MAC probe: CI green at 44ac8d5.
- DMA adapter, passive scanner, WPA2 LinkIo orchestration and packet conversion: implemented, combined CI pending.
- CardBus explicit authorization and DMA gates: closed; verify real firmware apertures and PCI drain before any activation.
- Remaining: resident LinkIo transport, entropy/rekey, DOS packet hooks and retained DOS allocation, physical qualification. No parent OS changes.

### Current qualification checkpoint — 2026-11-29
- See [living handoff](handoff.md) for current execution order and exact evidence. C4.5 root MMIO control passed; C4.7a build #91 green, physical run 46315399143 stopped at bridge staging/readback (0Ch=0082A800, 18h=00020200). Interlock retained; awaiting owner-confirmed reboot and verified recovery. Next: revision-specific timing correction with mock readback tests, then pinned qualification. DMA gate remains closed.

- C4.7c: exact observed timing pair accepted only on fixed rev32 slot-zero boot profile; masked-register regression tests added. Candidate CI pending; no physical activation until C4.7a recovery.

- C4.7c: build #92 and physical run 46317431791 passed activation and full restoration; SREV remains FFFFFFFF on both mappings. Next controlled investigation: socket/ExCA sequencing and bridge forwarding. DMA still disabled.

- C4.8a candidate: single change to standalone ExCA byte-write ordering (same-address volatile byte read immediately following each write, matching historical integrated Ferric 30094b0 exca_w8). No new writes, no changes to ExCA offsets/order, reset, voltage, bridge configuration, waits, DMA or cleanup gates. This tests posted-write completion, not register writability. Source CI and one pinned C4.8a physical diagnostic required. Compare SREV and full restoration to C4.7c; if unchanged, isolate next variable. Do not repeat previous artifact.

- C4.8a physical 46322357776 passed restoration; SREV still FFFFFFFF. C4.8b candidate extends post-reset settle only (100→500 ms), with exact sequence regression; source CI pending.

- C4.8b build #95 (46325980698) failed host regression only: mock delay recorder was not wired, observed [] instead of [250,25,10,100,500]. Corrected mock implementation only; production candidate unchanged. No physical deployment. Await new green CI.

- Root-cause investigation: [C4.8 research](docs/c48-mmio-root-cause.md); prioritize localized read-only diagnostic and integrated-derived control over additional delay experiments.

- C4.8b physical run 46328152402 passed 36 offline tests and full restoration, artifact 15336826731; both SREV maps FFFFFFFF. C4.9a adds fixed read-only MAPLOCAL.COM (FD0A AX12, 96-byte ABI) for same-session OHCI, provider socket and independent socket maps, full and single child maps, immediate host/bridge primary/secondary/child raw PCI status before and after full SREV. Fixed resource and memory-only gates; mapping failure stops, failed free retained. No device writes or arbitrary address interface. PTE inspection deliberately deferred pending safe Jemm-specific mechanism. Source CI and controller integration pending; do not repeat C4.8b.

- C4.9a build #98 (46328757742) failed host test compilation E0433: scripts/test-drivers.sh invokes rustc directly, so adding ferric-hw to Cargo.toml/lock was insufficient. Added the missing --extern ferric_hw argument to the Atheros provider host test command; no production diagnostic change. Target build and QEMU had not run; await green replacement CI. Do not deploy #98.


C4.9a physical run 46329620455 passed, controller d53d34519d3f5af265e5709763ed17a38cb615bf, source build #99 46329074427 cdf33c309765ebbba5d05105b199d28c0b37e3e6, artifact 15337067574, evidence 15337890843 (12024 bytes). 39 offline tests. Actual MAPLOCAL status0, OHCI F7EBF000 rev00000010, socket F7E00000 provider and independent state 30000829/control00000030, child F7D00000 full and single SREV FFFFFFFF. PCI status before/full/single identical A2100007 04900002 04800080 02900002. CBSTART phase7/status0, reverse unload and baseline restoration passed, interlock removed. Same-session root/socket mapping positive controls pass; child-specific translation/forwarding/endpoint remains unresolved; no new PCI error flags observed, not proof no abort. C4.9b next: safe version-specific Jemm page translation evidence and compare known-working integrated-derived no-DMA control, no timing sweep, no DMA or slot1, do not repeat artifact. No reboot needed.

- C4.9b local release comparison 46331903316 passed on LAZYDOG; official Jemm v5.87 archive SHA256 2584e43d02b5ebfaecd1ecd734a8b79ebef37b7df54e211190aa29e6b469f073, both installed root binaries exact byte match, release source tag resolves to 89cd461f539120cbb4c37f677987e64823930cc7. C4.9c extends MAPLOCAL ABI to v2 128 bytes: runtime VMM version, seven raw PTEs for owned provider socket/root/new socket/full child first and SREV page/independent SREV. Only JLoad v5.87 runtime version 00570005, system-owned aligned mappings, paging enabled; source-private FF800000 mapping region from exact release, no arbitrary DOS address interface. Validates physical frame, P/RW/PCD/mapped bit/no user before reads; stops safely on mismatch, controls must agree. No page table writes, no DMA. Prior C4.9a artifact not repeated. Controller must rehash live root JEMMEX/JLOAD and CONFIG.SYS immediately before activation, verify completion marker, parse v2 and retain interlock on cleanup failure; source CI pending. This is version-specific, not portable; no proof yet of live PTE correctness.

- C4.9c physical run 46333200446 green, 42 offline tests, evidence 15339036623 (11968 bytes), source build #101 artifact 15338741233. Runtime version 00570005 matches Jemm 5.87. Status8 bounded refusal on provider socket PTE F7E00677: correct frame F7E00000, P/RW/PCD/mapped flags present; diagnostic wrongly required USER clear. Jemm PageReserve sets USER and PageCommitPhys preserves existing low flag bits, even without PC_USER in requested flags. All remaining PTEs/register values FFFFFFFF are UNOBSERVED sentinels, not readings. CBSTART phase7/status0 and full baseline restoration verified, no reboot. C4.9d changes only diagnostic validation mask 417->413, accepts observed USER/A/D/reservation bits, retains frame/present/RW/PCD/mapped checks. Adds regression using exact live PTE, wrong frame and missing mapped flag. Controller parser must mirror mask and require prior C4.9c cleanup; no physical run before green new artifact. No driver mapping behavior changes, no DMA.


C4.9d physical run 46334504472 passed, job141572130321, controller d675ec8cb5c0ed946a36c594ce305c09629b5926, source build #102 46333637655 f533cbcb673a40d6609dd7576f779e1723755c5d artifact15339465918, evidence15338584676 (12092 bytes). 45 offline tests. Real runtime VMM00570005, MAPLOCAL ABI2 status0, seven PTEs F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617 all valid. OHCI rev10, provider/independent socket state30000829 control30. Both Atheros SREV FFFFFFFF despite correct frames. PCI status before/full/single unchanged A2100007 04900002 04800080 02900002. CBSTART phase7 status0, reverse unload and full restoration verified. No reboot or DMA. Incorrect page-table frames/required flags ruled out for sampled mappings, not all possible CPU/cache/bus effects. C4.10 next: review historical integrated 30094b0 CardBus/Atheros initialization, isolate a no-master/no-DMA comparison with exact preflight/rollback and PTE-positive controls, no simultaneous integrated provider, no arbitrary config writes. Do not repeat C4.9d or sweep delays. No physical activation until new source qualification and pinned order.

- C4.10a candidate: reviewed exact historical integrated 30094b04d77c96ed882a4e1b0aa79b6a6e66b982 cardbus.rs against current config.rs, platform.rs, power.rs and provider.rs. The historical code releases CRST before initial ExCA/socket disable, then asserts CRST during 3.3V application. Isolate only initial reset ordering on the exact audited slot0 ToPIC100/ALi/addresses, require Vcc/Vpp control zero, mask events first, release CRST before ExCA disable, keep 250ms off delay and existing ExCA byte order, voltage sensing, power-good, rail/post-reset timing, child memory-only and teardown unchanged. Normal paths and all rollback use original reset-asserted power_off. Added tests for order, unchanged delays and live-rail refusal. Do not enable bridge IO/mastering, endpoint master, slot1, or change posted-write settings in this candidate. This is a single historical-derived contrast, not a full historical control. C4.9d physical success and clean marker15339465918 required for controller order, reuse MAPLOCAL v2 and exact Jemm hashes. Source qualification pending.


C4.10a physical run 46336402923 green, job141577626464, controller f044f4d2b315068243fe8eec56f5241f7a132a1b, source build #104 46335254107 8e53490dd7d61d3406738392c9ed939db9b763cd artifact15339573233, evidence15340390950 (12129 bytes). First controller run46335743833 failed offline syntax (duplicate positional argument), corrected before physical. Actual 48 offline tests; CBSTART phase7/status0 timing0082A800 buses00020200 command04900000. MAPLOCAL ABI2 status0, VMM00570005, all seven PTEs unchanged and valid F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617. OHCI10, socket30000829/control30, both SREV FFFFFFFF. Raw PCI status before/full/single unchanged A2100007 04900002 04800080 02900002. Full reverse cleanup/restoration verified. Historical initial reset-order contrast alone did not restore MMIO. Next C4.10b: review isolated historical ExCA byte ordering (802/81E/816 vs 802/816/81E), and evaluate higher-value bridge/shared-slot forwarding differences before choosing next candidate. Do not repeat delays or mapping investigations. No DMA, no slot1 activation without separate resource/rollback audit; no reboot required. C4.10a completion marker15339573233 is next prerequisite.

- C4.10b candidate: isolate unassigned sibling bridge 00:11.01 command decode/master bits (BIOS 04900007 -> 04900000) before slot0 stage; exact rev32, header, bus4, BAR/windows zero, IRQ and status; full machine fingerprint confirms no responding bus4 devices. Claim sibling BDF via FRES first, retain claim on failed readback, restore exact BIOS command only after slot0 child/socket/config teardown, release sibling then slot0 lease. No sibling BAR assignment, power, reset, IRQ, bus routing or new decode/master; no writes to endpoint. Historical initial reset sequence retained as C4.10a baseline. This tests shared decode contention, not full historical two-slot initialization. Controller must explicitly allow only sibling command low16 7->0 during active captures plus existing shared legacy 44h delta; require exact original sibling at final, C4.10a completion marker15339573233, pinned Jemm and MAPLOCAL v2. Added sibling claim, refusal, command-only, rollback/readback/release tests; source qualification pending. Do not run old controller order on new artifact.

- C4.10c candidate: current integrated ferric-dos main 518ad728f884ea35246f110b474ce084badac1ea cardbus.rs explicitly reasserts MEM0 base/limit and bridge command after power-up and before child BAR configuration; also has reassert_stage5() when initial SREV invalid. Port first step only: same exact slot0 claimed window, verified socket power/reset released, AR2413 identity and child decode/master off, existing bridge command2, rewrite same MEM0 base/limit and command2 (W1C status zero), verify readback; original Snapshot restores on failure. No DMA, no I/O enable, no slot1 mutation. Remove C4.10b active sibling isolation from platform (retain reusable tested helper), retain C4.10a reset sequence. C4.10b physical run46338202372 evidence15341032700: both SREV FFFFFFFF, seven valid PTEs, sibling restored; final unrelated southbridge80 transient 01230009->00000009 stopped interlock. Read-only characterization46338986975 evidence15340814952 returned baseline nine samples and one 01330009 within established mask; no new mask. Controller recovery submitted separately, no physical C4.10c before recovery verified and green pinned build. Next C4.10d bounded memory-only Stage5 recovery if still invalid; current integrated full master/IO path not copied blindly.

- C4.10c physical 46341322096 green job141593424130 evidence15341698788 (12113 bytes), source #108 artifact15341464119, 55 offline tests. CBSTART phase7/status0, timing0082A800/buses00020200/cmd04900000; MAPLOCAL2 status0, OHCI10, socket30000829/control30, all seven PTE valid unchanged, SREV both FFFFFFFF, PCI statuses unchanged, reverse cleanup/full restoration verified. C4.10d candidate adds explicit one-shot CBSTART /R -> FD09 AX0F recovery in owned ready slot0 without consumer. Reassert same bridge window and memory-only command, then owned verified child timing/BAR/command2, D0 and retry byte already zero required, 10ms settle, no PMCSR writes, no I/O/master enable, no new mapping, no reset, original snapshots preserved. Controller must run original MAPLOCAL then invoke /R only if status0 and both SREV invalid, sample MAPLOCAL again separately, compare exact active/post PCI and cleanup; any failure retains interlock. Require completed-15341464119.json. Source CI pending; not full integrated recovery with mastering, and no hardware until pinned green artifact.

- C4.10d source #111 run46342705285 green 0f49677d51d6a55a26748e84e7822fe9d8fc9c18 artifact15343150547; independently verified archive 252623 bytes SHA256 5eeb2b0a67645357d26e8d3764f1156ffd7bb148bf7906854927dcd744841a74 and all eight approved binary hashes. Controller c471247403d3263c5f5e1ef5a6a68df9c10f69e2 pins exact artifact, prior C4.10c verified completion and recovery markers, baseline/Jemm, one retry only on valid translations and both invalid SREV, separate MAPAFTER capture and unchanged restoration gates. Physical outcome pending; no DMA or reboot.

## Current C4.11 reconciliation — 2026-11-30
- Latest physical evidence remains C4.10d resume run 46343551887 / evidence artifact 15343705431 (SHA-256 59363770a27310fc5f7814dc324645afd6ed804d02352c6815de293c06d24c31): both SREV reads FFFFFFFF, seven valid PTEs, PCI status unchanged, normal stop/reverse unload and restoration verified. It used Ferric Drivers build #111 on this working branch.
- Source fix commit b4d6f94e8e49816500465f1ed505b958bf627a25 is included in CI-tested tree fe0f4f1fef4fbc6b3235e8122aa9509b5ca070f3. PR #1 remains open, draft and unmergeable, 20 commits behind main (46572be17da3c3238f1ac6eee32938b937a04ab9). PR #5 remains a separate docs-only branch.
- GitHub Actions run 46353050666 succeeded for commit fe0f4f1fef4fbc6b3235e8122aa9509b5ca070f3. Pinned artifact 15346768941 is 252618 bytes, SHA-256 9fa828975ea4e4656f0ed4e4eb157802462523b9aef62ec562e953d840f9bca9. The downloaded ZIP digest matched GitHub metadata. Key members: ATH5K.JLM 01e93ae08869d93ff4f9d4ff93767dd67c070282783794adfb8500cfcda1ace0; CARDBUS.JLM d9d10a378bbc9edc3a03af05847ad77497c53f60ea182b465a28d4cf6dfe0821; CBSTART.COM 4aecf9901735c4c9aaa3604f7251c7998142c09d19cc0dad06db0c38a350173c; CBSTOP.COM f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8; FRES.JLM 150a08790000dcd6774771295b8e1b46c526edf8bc38721e24b2864f4fd24eb0; MAPLOCAL.COM 17512e519724060be8ced093dc299a31f1720d5ca056b27d56e77c44b18d8adb; MMIOCTRL.COM 0dffdeea07d59e4b61d6a1de0ba0dbcecc185d84dbf67ae24198034c4ec0e302.
- The fix normalizes generated PX JLM COFF timestamps to SOURCE_DATE_EPOCH and adds three normalizer tests. Local host/target/purity gates and all seven QEMU scenarios passed; two same-container builds were byte-identical. The GitHub run passed all workflow steps. No physical qualification follows from these software gates.
- No distinct safe C4.11 contrast is supported: Stage 5 memory-only reassertion was already exercised, while the broader historical initializer includes bus mastering and both-slot behavior outside scope. Next work is read-only ToPIC100 forwarding and lower-aperture resource feasibility. Do not repeat hardware activation; no DMA, sibling activation or automatic reboot.

- 2026-12-01 late: option 6 (Ferric-wired AGENTD) built and installed; C4.12 adapter support for profile 6 committed locally in dynabook-agentd (aa0f91e, unpushed). All three profile-6 boots hang in NETINIT with both the instrumented core and the 11-25 core — instrumentation acquitted. C4.12 run parked pending the 82550 config/EEPROM diagnosis (PXE error cleared by a battery pull; PCIEVID still shows Detected Parity Error + dropped BAR bits on 00:0A.00). Next evidence: EEPROM dump + checksum probe; idle-device config re-read.
- 2026-12-01 night: EEDUMP built and run in both available contexts — V86/EXEC read is bit-doubled (sandbox artifact), idle standalone read is all-FFFF (EEPROM interface needs driver init). PCIEVID idle re-read confirms the 00:0A.00 config anomaly (DPE bit + BAR high bits) is not driver contention. Next: surface ee_cksum/ee_width via the Ferric diagnostic call + NTEST, run under a manual option-3 JLOAD of a main-tree core.
- 2026-12-01 night, later: NTEST prints ee width/cksum from the diagnostic; the audio-line core does not populate those bits (width=0 with macsrc=1). EEPROM contents ruled valid by the battery-pull argument (PXE healed with no bits changed). C4.12 remains parked on the NETINIT/config-path fault; next angles: BIOS defaults reset, watched NETINIT with the audio-line core.

## C4.12 profile 8 bundle follow-up

Use a fresh source artifact from the `bb6aab5` driver source and add only
the read-only `FD01CHK.COM` utility. Verify the original eight qualification
files against the prior hashes and test both probe results in FreeDOS/Jemm
before handing off provenance. The coordinator repin and physical run are
separate; do not reuse the non-repeatable prior artifact.

## After formal C4.12: resource rollback and DMA evidence

The fixed profile 8 run completed on the exact source artifact pinned in
issue #13. Keep its result scoped to slot-zero activation, register
localization and restoration. First harden the offline partial ownership
path. Then specify how actual engine idle and outstanding writes would be
observed independently before authorizing a DMA-capable candidate. No
hardware run, DMA gate change, or boot-profile replacement in this slice.

## Gate D: investigate a PCI read-completion witness

Review the [candidate and evidence gaps](docs/cardbus-dma-read-witness.md)
before designing a separate observational order. Keep engine-idle checks,
child isolation and ordered host visibility distinct. DMA remains disabled.

## Gate D: classify saved MMIO cache evidence

Use the [offline decoder and evidence contract](docs/gate-d-mmio-evidence.md)
to check the SREV page when a complete capture is available. Review any
future collector separately; no live device, profile or DMA authorization.
