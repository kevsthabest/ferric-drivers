# DynaBook standalone ATH5K: release gates

**Status: not ready to run or deploy.** This is an evidence checklist, not a
hardware order. Keep the existing working profile and production DMA gate
unchanged. The first release can use ATH5K alone; DWA-130 qualification is a
separate track.

| Gate | Evidence required to close | Current state / next action |
|---|---|---|
| 1. Hardware admission and clock | A separately reviewed read-only target collector derives current ownership, translation, PCI path and memory-policy evidence, and both engine and independent clocks are qualified on the intended profile. | Offline admission checks and the watchdog model exist. Validate exact firmware provenance and clock choice, then measure timer progress and service delivery with mastering off. No target clock is qualified. |
| 2. Test package, order and recovery | New test-only artifact; exact successful source CI/commit, artifact ID, archive hash and file hashes; reviewed fixed private adapter and order; verified cold recovery and baseline for the previous retained run. | The QEMU integration and memory diagnostic are not transfer artifacts. The earlier memory report remains consumed and is not recovery evidence; don't replay it. The test profile remains unchanged until a new order is accepted. |
| 3. Functional wireless transfer | One reviewed run with a distinct wired control path and wireless peer. Require validated FDC1 bytes, genuine successful exit, matching independently collected peer and DOS receipts, and independently checked route. Record local stop as pending recovery. | The offline evidence join is testable now. The radio, actual backend, peer/AP path and recovery have not passed. No repeated dispatch or further target commands after transport loss. |
| 4. Separate production DMA drain | Independently establish host-memory completion and a safe release condition under both normal and failure paths, tied to the exact chipset, bridge, firmware and memory policy. | No qualifying drain witness. A transfer pass, queue idle, mastering disabled, a readback, unchanged guards or a delay does not qualify drain. Do not loosen `DRAIN_QUALIFIED`. |
| 5. Standalone promotion and rollback | With production safety qualification complete, verify an opt-in no-`FERRIC.JLM` profile on the DynaBook, package pinned drivers, and boot a tested rollback to the known-good profile. | Keep the current profile as default. Use separate test media/menu entry; qualify cold boot, association, bidirectional traffic, inactivity/reconnect, an extended transfer with matching hashes, and the exact rollback. Promote only after the log, support list and rollback package are reviewed. |

## Clock candidate intake

[ACPI 1.0 PM timer definition][acpi1] and the [later ACPI fixed-hardware
description][acpi64] describe an optional read-only fixed-frequency PM
timer. This may be a second measurement source rather than another read of
the BIOS tick. Presence and usability on this DynaBook are not assumed.
The [host-only FADT inspector](../scripts/check_watchdog_fadt.py) accepts an
original firmware table only against an independently obtained digest and
checks declared size, firmware checksum, timer block length, address
agreement, and supported I/O access shape. It never opens I/O, writes PCI
configuration, enables decode, or chooses an address from a guess. Its
output is explicitly **not qualified**.

The 132-byte revision-2 FADT layout documented by [ACPICA][acpica-fadt]
ends before the extended timer address. In this one short revision/length
pair, validate the legacy fixed block without inferring an extended register.
Other partial extended lengths remain unsupported. Historical data only
supports compatibility work: it does not establish the current boot's
firmware map, timer decode, counter progress or watchdog delivery.

[acpica-fadt]: https://github.com/acpica/acpica/blob/master/source/include/actbl.h

### Read-only DOS discovery boundary

The [ACPI root-pointer definition][rsdp] identifies the conventional
firmware scan windows. The isolated DOS fixture scans only those windows,
requires exactly one matching record across both windows with valid
checksums, and
writes one new scratch receipt (signature, physical origin and 20 or 36
bytes). Neither the DOS fixture nor its host receipt validator follows the
root pointer. The QEMU smoke uses SeaBIOS and rejects a replay rather than
overwriting the receipt. After a successful CI smoke, a separate diagnostic
artifact contains the exact VM-tested DOS utility and its hash. It is not
in the regular driver bundle, contains no target firmware data, and is not
permission to deploy. This is not a FADT capture or a clock test.

For a real capture, first review a fixed diagnostic package and private
coordinator order. Verify wired test profile and known-good boot hashes,
obtain a fresh cold-recovery/baseline receipt, and leave the previous
interlock decision to the coordinator. Run only in new scratch space on
the existing profile with no driver loads. After collecting the root
receipt, require independently captured firmware memory ranges and a
separate reviewed **read-only** root/FADT export; reject ambiguous pointers
or non-firmware spans. Keep raw data and collection hashes private. A
positive root-pointer receipt does not authorize probing the clock address,
starting DMA, or reusing the consumed memory artifact.

The [host-only chain validator](../scripts/check_acpi_timer_chain.py)
checks that the supplied RSDT or XSDT is the one named by the pinned
pointer, uses the XSDT when it is present rather than falling back after
a mismatch, and binds the complete ordered child-header index to the
root. It requires exactly one FADT, matching header and full table bytes,
independent hashes, and non-overlapping extents wholly inside approved
firmware ranges. This does not read live memory or qualify a timer. A
future capture adapter must supply those ranges and same-boot evidence
independently. In particular, an extended timer address with an unspecified
access size is not enough to approve a sampling method.

Do not act on the candidate until the platform owner and coordinator bind
the captured table to the live firmware/boot profile, verify timer decode
without altering it, and review a fixed read-only sampling method. At the
nominal 3,579,545 Hz, a 24-bit counter wraps about every 4.69 seconds, which
is shorter than the current 180 BIOS-tick budget. A single modular
start/end read is therefore insufficient. Require a maximum service gap
proved shorter than a wrap, and test delayed or missed service and
power-management transitions. Reject missing, incoherent, or ambiguous
samples; do not substitute the BIOS clock, or assume a counter that runs
also gives us a callback while DOS is blocked. First prove sampling and
delivery with no mastering. If no supported FADT is available, leave the
clock gate open rather than invent a port.

### Offline extraction from saved firmware regions

The [snapshot extractor](../scripts/extract_acpi_snapshot.py) accepts already
saved firmware bytes against ordered, nonoverlapping, exact physical-range
pins from the same boot as the separately pinned RSDP receipt. It caps the
total saved data at 4 MiB. It verifies each range hash and the preferred root
checksum before decoding the root's ordered entries. It slices only whole
approved extents and refuses bridging two adjacent ranges, ambiguity or an
invalid XSDT (no fallback). It sends the derived root, child headers and FADT
through the same chain validator. The derived hashes inherit the original
snapshot authentication rather than constituting new independent evidence.
No live collector is implemented here. Keep snapshot bytes and provenance
private; an archived or cross-boot dump cannot substitute for a live baseline.

## Evidence and rollback

Use the [joined host verifier](../scripts/check_dma_functional_evidence.py)
only after the trusted coordinator has independently authenticated the
order, the DOS exit/log hash, and the distinct wireless peer receipt. It
checks the same run on both sides; it does not authenticate the producer,
prove a radio path on its own, clear an interlock, or approve a release.
Follow the private coordinator's fixed-adapter and artifact acceptance
process before a real run.

For the release bundle, pin exact build inputs and output hashes, module
load order and supported hardware IDs. Preserve a byte-identical copy of
the known-good boot files and binaries independently of the candidate.
Exercise the rollback on the separate candidate profile before any
default switch; verify the restored boot and wired control baseline.
Rollback after an uncertain DMA stop requires verified cold recovery
first, not a force unload or a return to an older profile in the same boot.

[acpi1]: https://uefi.org/sites/default/files/resources/ACPI_1.pdf#page=77
[acpi64]: https://uefi.org/htmlspecs/ACPI_Spec_6_4_html/04_ACPI_Hardware_Specification/ACPI_Hardware_Specification.html#power-management-timer-pm-tmr
[rsdp]: https://uefi.org/sites/default/files/resources/ACPI_1.pdf#page=91
