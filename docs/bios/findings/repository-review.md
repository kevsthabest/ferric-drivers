# Related repository review

## Scope and snapshots

Read-only review of local checkouts on 2026-12-01; no files in those repositories were modified, no builds/tests were run there, and no physical AgentD job was dispatched.

| Project | Local evidence reviewed | Snapshot / status |
|---|---|---|
| Ferric DOS | `D:\ferric-dos\README.md`, `docs/hardware/SUPPORT-MATRIX.md`, selected CardBus, EHCI, SD, power, VBE and datasheet notes | HEAD `ab07302`; pre-existing modified boot files/CardBus note and untracked `release/` preserved |
| Ferric Drivers | `D:\ferric-drivers-c411`, including `docs/drivers/{usb,sd}.md`, `docs/cardbus-extraction.md`, `crates/ferric-cardbus`, `crates/ferric-ehci`, `crates/ferric-sd`, `crates/ferric-pmu`, `LICENSE`, `NOTICES.md` | HEAD `a38f34f`; clean when inspected. `D:\ferric-drivers-8171ca594eb8fa7c2ccbb55dce9701e69d299701` is a docs/output-only snapshot without a Git checkout. |
| Dynabook AgentD | `D:\ath5k-work\dynabook-agentd\README.md`, `SPEC.md`, `docs/c43-qualification-2026-11-29.md`, tests and source inventory | HEAD `8bc8dfe`; pre-existing untracked Python `__pycache__` preserved. Configured origin is the requested GitHub URL; public URL returned 404 during this review. |

The Ferric DOS repository itself has a dirty worktree predating this review. Its source and generated outputs were left untouched. The requested AgentD URL is currently not publicly readable, but a local checkout with that configured origin was available for inspection.

## Hardware research and implementation leads

- **VERIFIED, from Ferric DOS documents:** the SS 2000M support matrix separates detected, functional and resume-tested states and points to detailed silicon captures. Existing notes cover ToPIC/CardBus, EHCI/OHCI, Toshiba SD, M7101 power management, M5451 audio, Intel Ethernet, VBE, and hardware inventories. These are useful candidate sources for validating BIOS claims and device identity; each capture retains its own date/configuration and cannot establish firmware behavior by itself.
- **CORROBORATED by repository docs and code:** Ferric Drivers are Jemm loadable modules hosted by a resident DOS core and invoke platform services. `ferric-ehci` has a portable protocol/model crate, while the register-access seam performs PCI discovery/configuration and hardware control. The pure parsing/policy ideas can inform BIOS analysis; the JLM service ABI, protected-mode runtime, DMA services and DOS clients are not drop-in firmware components.
- **CardBus:** `docs/cardbus-extraction.md` separates pure resource validation and transaction logic from platform writes. The current project notes explicitly warn that the integrated driver uses fixed bus/window settings and that earlier paths enabled child mastering early. Useful design references are the evidence/provenance gates and snapshot/rollback model. Do not transplant old activation values as BIOS initialization guidance.
- **USB:** `ferric-ehci` documents an EHCI protocol core based on the specification, separated from its Jemm hardware seam. The seam contains BAR sizing/assignment, PCI writes, legacy handoff and controller bring-up; none of that code is a passive BIOS capture helper. Existing physical captures can help compare device enumeration and BIOS-disabled states, with the limitation that they record one machine's later DOS state.
- **Toshiba SD and ALi power:** the SD module documents a read-only sector path, but it sends SD commands and writes controller configuration/MMIO registers. The PMU module drives throttling/backlight and SMBus paths. Both are active hardware drivers; their read-only data path does not make initialization passive or suitable for BIOSPROBE.
- **Other requested topics:** Trident VBE, Ethernet and ALi M5451 notes/code provide device-specific behavior and observed register/resource state. Most implementations depend on DOS/Jemm APIs; treat them as reference material until individual algorithms, initialization side effects and build/runtime assumptions are reviewed.
- **Datasheet limitation:** the checked-in hardware index says the available M1533 document is an older preliminary family reference, while the DynaBook uses an M1535-family part. It is not sufficient authority for exact target silicon register writes. Toshiba SD and ToPIC references are more directly device-specific, but still need board and revision checks.

## AgentD testing infrastructure

The local README describes a foreground DOS network daemon with authenticated commands, file transfer, captured command output and reboot/test-mode support. It is an orchestration/testing layer that runs over an already selected network stack; it does not initialize the laptop's hardware. Although its design supports inspection and test execution, `EXEC` makes hardware dispatch possible. The current plan's no-dispatch rule remains controlling. Its qualification report also records a stopped, unqualified C4 state with residual PCI configuration differences and an interlock; this is a reason to preserve that worktree and avoid invoking the daemon or its tests here.

Potential future value is reproducible staging/result retrieval for an explicitly authorized controlled test, after current interlocks are resolved and a test-specific approval exists. AgentD is not part of BIOSPROBE v0.2 and should not be used to test a firmware probe without a separate review and approval.

## License and reuse notes

- Ferric DOS declares workspace metadata `GPL-2.0-or-later`; its README says the licence inventory is a project deliverable and identifies components with different upstream terms.
- Ferric Drivers likewise declares `GPL-2.0-or-later`, but `NOTICES.md` identifies the USB core as **GPL-2.0-only** due to USBDDOS derivation and preserves ISC notices for ath5k/ar5k-derived material. It also records external references/terms for CardBus. Do not treat workspace metadata as overriding per-component notices.
- The EHCI pure core documents a spec-derived implementation with no code taken from an existing implementation, which is a cleaner candidate for design reference. Any copying still needs the source file's own notice and history checked.
- AgentD's local checkout showed no root `LICENSE`/`COPYING` entry in its tracked root listing during inspection. Its license status is therefore **unresolved**; do not copy its source into Ferric BIOS until the applicable license is established.
- These are repository observations, not legal advice. Before code reuse, identify the exact source file and commit, trace its provenance/headers/NOTICES entry, preserve required notices, and confirm the intended target's license compatibility.

## Disposition

Reuse hardware captures, specifications and pure algorithms as evidence/reference material. Do not directly reuse DOS executables or JLM modules in firmware. For BIOSPROBE, port only independently reviewed passive collection logic; exclude PCI writes, BAR sizing, CardBus power/reset, USB/SD commands, CPU throttling, SMBus transactions and all AgentD `EXEC` dispatch. No code was copied in this review.
