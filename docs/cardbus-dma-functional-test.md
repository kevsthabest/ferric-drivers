# Standalone AR2413: quarantined functional test plan

**Test-only design and evidence. Not an executable order.** The isolated
preparation and memory rehearsal packages are not transfer packages. This
document does not authorize staging or a hardware run. The goal is to see whether the standalone
driver can transfer data using DMA, not to certify safe unload. Ordinary
`ATH5K.JLM` and `DRAIN_QUALIFIED` stay unchanged.

## Current stop point

The production [resident adapter](../crates/ferric-ath-provider/src/dma_platform.rs)
uses the same drain gate to refuse startup and mastering. Turning that flag on
would also let a short delay stand in for a real drain in the production
teardown path. Do not change it for this experiment. The previous Profile 8
[Gate D collector](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427391617)
was read-only mapping evidence. It is not the binary or order for a DMA transfer.
[The host-visibility model](https://github.com/kevsthabest/ferric-drivers/pull/37)
cannot establish the missing hardware drain guarantee.

## Before building or dispatching

1. Review a **separate, unmistakably test-only artifact and private one-shot
   order**. It must be distinct from shipping binaries and never appear in a
   default boot, release bundle, or general install path. Require artifact,
   constituent-file and controller pins, and offline negative tests for attempts
   to start the build in a normal profile or a second time.
2. Prove the allocation stays locked and exclusively owned for the entire test
   boot. Use only a dedicated predeclared region for all test descriptors and
   payload buffers. Prove the exact extent, descriptor targets, and guards
   before allowing device bus mastering. Split this into two actions: prepare and
   report with mastering off and no engine start, then independently validate
   the report on the host against the pinned order. Only the coordinator may
   request a separate start, bound to the same boot and a single-use run token.
   A report mismatch, stale token, changed map, or ambiguous preparation cannot
   authorize start. DOS process termination or transport loss must not free
   any of it. No software buffer check supplies an IOMMU or
   protects arbitrary memory from a malfunctioning device.
3. The test build must not expose normal detach/unload/restart or an unlock
   path after any attempt to enable mastering. Every stop path, including a
   timeout, can report a verdict but retains the region, linked mappings and
   resource claims. Where hardware still responds, stop submissions, verify
   engine idle and read back child bus-master disabled; that isn't proof of
   completion and doesn't release ownership. Test the retention behavior on
   success, late/failed stop, malformed read, and lost control connection. After
   any transport timeout or loss issue no further target commands and do not
   reconnect. Record stop as unverifiable and leave ownership and the interlock
   retained; do not manufacture a successful stop from an earlier checkpoint.
4. Use a disposable standalone boot with a verified wired control session and
   an operator at the console, no resident Ferric core or other test running,
   and working volumes protected from test writes. Validate the reboot/recovery
   baseline; no automatic reboot, profile edit, forced unload, or interlock
   reset. Use a bounded internal fixture with no packet-driver registration or
   second network stack on the control interrupt. A distinct wireless peer
   supplies route evidence; the wired control channel is never the data path.
5. Write versioned, monotonically numbered checkpoints before and after each
   potentially blocking operation, including submissions and stop. Flush to
   isolated sacrificial media, demonstrated durable in rehearsal, and retain
   records on the host as received. Neither DOS RAM nor a pending command's
   output counts as durable evidence. Missing, truncated or out-of-order
   records cannot satisfy a pass. Recover prior-boot evidence only after the
   owner confirms a cold restart and the coordinator verifies freshness and
   baseline. Do not write to working volumes.

## Offline preparation verifier

The [host-only verifier](../scripts/check_dma_fixture_map.py) tests synthetic
reports against independently supplied order pins and expected boot/run
identifiers. It checks the exact reported allocation, protected boundaries,
and descriptor links and payload extents. It does not capture descriptor
bytes, establish physical residency, attest a real lock or mastering state,
or mint a hardware start token. The DOS producer and test adapter must still
derive the snapshot from actual allocation/lock state and descriptor bytes,
check the guards before/after, and prevent changes between approval and start.

## Offline fixture implementation

The [test-only DOS-side state core](../fixtures/ath5k-dma/session.rs) is
`no_std`, with no allocator, device I/O, normal driver registration or unlock
path. It consumes the private start token before the first mastering attempt,
allows one TX and one verified RX, and refuses stale state, replay, late
progress and a bad stop. Its success means pending recovery, never released.
The public wire run ID is distinct from the private start token; the token
must never go over the radio.

The [Linux peer](../scripts/ath5k_dma_peer.py) accepts one fixed Ethernet
payload on an explicitly pinned, distinct wireless interface and sends one
fixed reply. It binds the interface, pins both unicast MACs, enforces a time
and receive budget, validates the exact run ID and payload, and compares both
endpoint SHA-256 receipts. A short send, invalid test frame, missing reply or
different receipt cannot pass. This is a lab protocol, not cryptographic
authentication; use a controlled fixture network. An approved adapter must
validate the interface and topology independently. The real Linux wireless
binding and AP forwarding of the experimental EtherType are untested; the
host suite uses fake sockets only.

The [offline transfer runner](../fixtures/ath5k-dma/transfer.rs) connects these
session checks to an abstract platform. It consumes the one-shot token,
rechecks preparation, durably records authorization before a mastering
attempt, arms RX before TX submission, and requires a validated retaining
stop plus the final durable checkpoint before reporting local completion.
It checks elapsed time around operations and during polling, with a
separate call budget if the clock stalls. The in-memory fake tests order
and refusal, not actual durability or hardware behavior. Any fault ends
platform calls; the real backend must bound each individual operation
and needs a separately reviewed responsive-error recovery path. A local
success is still pending cold recovery and requires independent peer
evidence; there is no release path.

The runner emits a fixed `FDC1` record for each checkpoint: 4-byte magic,
1-byte sequence, 1-byte stage, two reserved zero bytes, 4-byte little-endian
elapsed ticks, 16-byte boot ID, 16-byte public run ID, and the 32-byte
prepared-map digest. The private token is never recorded. The
[host validator](../scripts/check_dma_transfer_log.py) requires an
independently obtained SHA-256 digest and IDs, exactly ten 76-byte records
in order, and nondecreasing ticks below the deadline. A partial prefix may
aid diagnosis but does not satisfy this gate. A valid log is not proof of
flush/durability, peer receipt, drain or release. The still-missing DOS
sink must create the log exclusively on the designated scratch media and
commit each record before acknowledging it. The separate file-fed DOS
rehearsal (`sh scripts/test-dma-log-qemu.sh`) exercises that write pattern on
a disposable FreeDOS floppy: exclusive create, exact writes, DOS commit,
and checked close. It covers replay, truncated and oversized input,
a genuinely full floppy, and an injected commit error. The host validates
the full log and rejects the partial prefixes. This is not a linked resident
backend, and emulator success does not prove target storage durability.

The runner also enforces the protocol through its abstract LogIo backend:
create new before the first record, require an exact write and commit for
each record, then close successfully after the final record. A short write
or any file error is terminal, with no further platform operations. The
coordinator must require a successful terminal result as well as parsing
and hashing the file: the last bytes can exist even after a final commit
or close error. There is no live DOS adapter in this slice.

The [foreground mailbox](../fixtures/ath5k-dma/foreground.rs) models the
next boundary without a resident or DOS file calls. The resident yields
one FDC1 record, returns, and is parked until the trusted foreground
client commits that record (and closes the last) and sends `FDA1` followed
by the exact 76 bytes. A second offer, skipped stage, stale or mismatched
echo, lost session, or late acknowledgement is terminal. The resident must
supply its own monotonic time; the echo is not authentication or evidence
that DOS flushed bytes. Host validation and exit status remain mandatory.
The synchronous mock and the network-free FreeDOS/Jemm v5.87 rehearsal now
share the real resumable sequencer. FGREH has a simulated engine only; FGRUN
checks independent boot, run and map pins before writing each record. The
host checks the floppy bytes and terminal status separately. Both polls
yield, and a missing or wrong echo cannot advance the engine. The wrapped
buffer, replay and invalid bindings refuse. Even a file with all ten
records does not pass after a failed final echo. The low-memory range check
is not V86 caller authentication. This fixture is not published or
suitable for hardware, and never calls DOS from protected dispatch.

### Revalidation immediately before mastering

The pre-authorization snapshot and the post-confirmation admission sample
are separate. Disk I/O occurs between them. A future target backend must
take the second sample within the same serialized operation as the proposed
first hardware write. Preserve claims and control of the device and memory
throughout the sample, comparison and write; if that exclusion, freshness
or timing cannot be demonstrated, refuse before writing. Do not accept
cached preparation, a replayed receipt, evidence from a different boot or
a verdict retained for a later dispatch.

| Input to revalidation | Present evidence | Still required for the target collector |
|---|---|---|
| Boot/run and approved prepared-map digest | Session and host verifier bind IDs and independently provided digests. | Trust the coordinator's pins and session, recompute the live map evidence, and never copy identity from device-supplied data. |
| Exclusive retained page and supervisor translation | VCPI owner receipt is distinct from Jemm's mapping; the sealed-page verifier brackets live descriptor/guard reads with PTE and VDMAD translation checks. | Verify the same boot-owner receipt, keep the reservation and resource claims live, and bind the fresh translation to that exact frame. Neither the PTE nor VDMAD proves exclusive retention. Validate the actual TX control fields and expected payload separately. |
| PCI/CardBus path and engines | The memory-only PCIEVID gate qualifies a saved slot-zero inventory. CBPREP does not grant mastering. | Read the pinned bridge and child path live, including BAR/window, forwarding, socket/sibling state and a fresh endpoint identity read. Both command words must still be exactly `0002`; verify independently the engine has not started and the claims are still held. Never hash changing status bits as static identity without an explicitly reviewed mask. |
| Effective cache/memory policy | The existing PTE and VDMAD results show mapping. | Recheck qualified CPU cache/memory-type evidence for the live span (including relevant aliases) and MMIO policy; do not infer it from PTE bits alone. Unsupported or missing evidence refuses. |
| Time and abort authority | The software sequencer has a deadline, bounded polling and an abort latch; the QEMU stub supplies the VM's clock during dispatch. | Prove an independent monotonic deadline is observed even when DOS does not return. No DOS calls or normal unload from a watchdog. Define a reviewed retaining stop for responsive errors. On transport loss, issue no more remote commands; do not infer success, retry, free, or clear the interlock. |

The [offline admission comparison](../fixtures/ath5k-dma/admission.rs)
rejects absent or changed evidence and does not write to hardware. It is not
a live collector, authenticator, watchdog or authority to start. The eventual
private order must define the exact versioned capture and digest format;
the executable backend must supply observations from the same serialized
live checks, not construct them by copying pins. No part of this comparison
proves posted-write drain or enables production DMA.

### Parked watchdog contract (offline model)

The sequencer's separate watchdog seam models a periodic service with an
independent elapsed-time source, using the same attempt epoch and bounded
tick units. Deliver at most one observation per independent tick. Expire
on missing, duplicate or regressed watchdog progress, regression of the
engine clock, or either clock reaching the absolute deadline. Neither
foreground acknowledgement nor watchdog activity resets the deadline.
The host tests hold the engine clock frozen while the service expires
outstanding records before and after the simulated mastering attempt,
including the final echo. The timed-out path cannot run an engine step
or convert a saved record into success.

This is not a timer driver. A candidate target must demonstrate periodic
delivery when DOS is parked, establish clock provenance and servicing
latency, and serialize state changes without calling DOS or performing PCI
or MMIO from an interrupt. If service delivery itself stops, the model
cannot run: a separate coordinator timeout retains the interlock, never
proves a stop, and triggers no reconnect or retry. The real backend must
bound the time of each operation and account for any time interrupts are
masked. A separately reviewed responsive retaining stop, independent peer
receipt and verified cold recovery still stand apart.

Still to connect: the separately named DOS resident that owns the region for
the whole boot, verifies the actual descriptor snapshot and guards, writes
durable checkpoints, and feeds these state transitions from the actual
shared ATH5K engine. Reuse descriptor formatting, RX decoding, and engine
checks, not the production lease startup/shutdown shortcut. Arm the pinned
RX buffer before submitting TX: the peer replies immediately and its frame can
arrive before software observes TX completion. A receive completion is not
allowed to expand the predeclared fixture budget. Check time while polling,
not only between state transitions. The resident and adapter must prove
these constraints with fakes and target build gates before any physical run.
No shipping build targets or production source are changed by this slice.

## One-shot buffer preparation source

The isolated [fixture crate](../fixtures/ath5k-dma/Cargo.toml) now has a
source-only memory backend behind `jemm-fixture` for the freestanding
i386 target. It has no JLM entry point, coordinator order, or production
build dependency. It reserves and commits one fixed supervisor page, then
uses VDMAD **only to verify translation**. The pinned Jemm implementation
of [VDMAD](https://github.com/Baron-von-Riedesel/Jemm/blob/e96bb6bb80cbdc3e6585544db79a6b133a5566dd/Tools/JLOAD/VDMAD.ASM#L66-L133)
walks page-table entries; its successful return alone is not an ownership
or pin guarantee. The allocation path is
[Jemm VMM reserve/fixed commit](https://github.com/Baron-von-Riedesel/Jemm/blob/e96bb6bb80cbdc3e6585544db79a6b133a5566dd/Tools/JLOAD/VMM.ASM#L1430-L1651).
Verify that this source corresponds to the actual staged Jemm binaries
before relying on it. Keep the future resident loaded until cold recovery.
The backend has no free, decommit, unlock, stop or master-enable operation;
a failed allocation or verification cannot yield a second reservation.

The page has disjoint RX/TX descriptor and payload slots and deterministic
guards covering all gaps. The test order must authenticate a separate boot-owner reservation before
the rehearsal runs; the fixture may never supply or replace that address.
Boundary arithmetic, descriptor targets, lengths, guards, and all slot bytes
are checked before sealing. In the general buffer API, TX words 2, 4 and 5
are compared to the caller's expected words, not independently decoded as
valid TX controls. The memory-only rehearsal below supplies its own fixed
zero values for those words; transfer descriptors will need a separate
semantic check.
The sealed view cannot write through the fixture API. It can recheck
address translation and readback immediately before a future start. That
check does not authenticate the report, approve the one-shot token, check
on-air framing, or establish host write drain. The single-descriptor
geometry is still unqualified on silicon.

Host test: `sh scripts/test-drivers.sh --host-only`. To compile only the
opt-in i386 library from the repository root, use the pinned toolchain:

```sh
CARGO_TARGET_DIR=/tmp/ferric-ath5k-fixture \
  cargo build --release --manifest-path fixtures/ath5k-dma/Cargo.toml \
  --features jemm-fixture --target "$PWD/targets/i386-unknown-none.json" \
  -Z build-std=core -Z json-target-spec
```

**Still required:** resident lifetime and platform-provenance integration,
an independently pinned physical extent and emitted map, durable evidence
before token consumption, and a no-mastering mapping/containment rehearsal.
The transfer engine, fixed coordinator order and actual radio exchange
remain separate; do not load or dispatch this source-only slice.

### Memory-only rehearsal source

The [rehearsal wrapper](../fixtures/ath5k-dma/rehearsal.rs) initializes all
4096 bytes with fixed, non-transmit test contents, seals the page, and checks
both payload areas, descriptors and guards with translation checks before
and after readback. The host regression flips each byte independently and
requires rejection. No PCI operations, engine path, token, or DOS entry point
are linked. The wrapper takes the boot's one reservation attempt; never reuse
the rehearsal page or immediately switch the same boot to a transfer fixture.

The framed `DMA_MEMORY_REHEARSAL v1` diagnostic is deliberately **not** a
prepared-map report. It asserts no live master state, allocation lifetime,
boot identity or durability. The resident still needs trusted preflight, the boot-owner receipt, and a
durable sink on disposable media before any laptop rehearsal. No address
observed from a prior boot can stand in for this boot’s receipt.

### Jemm 5.87 provenance and explicit physical mapping

The [official v5.87 binary archive](https://github.com/Baron-von-Riedesel/Jemm/releases/download/v5.87/JemmB_v587.zip)
was verified offline against the controller's pinned archive SHA-256.
Both JEMMEX.EXE and JLOAD.EXE exactly match the individual hashes recorded for
the successful PCI-only run. The relevant VMM, VDMAD, VCPI and JLM include
blobs are identical at the final v5.87 tag and the previously reviewed
v5.87pre1 commit. This is provenance for that captured baseline, not evidence
of which binaries are loaded in a new boot; repeat the binary and profile
checks before any new run.

[The release VMM source](https://github.com/Baron-von-Riedesel/Jemm/blob/v5.87/Tools/JLOAD/VMM.ASM#L1698-L1763)
shows that `_PageCommitPhys` installs PTEs for a specified frame and sets
the mapped marker. It does **not** allocate the frame or exclude it from
other owners. [VCPI DE02](https://github.com/Baron-von-Riedesel/Jemm/blob/v5.87/src/VCPI.ASM#L148-L168)
reports a ceiling derived from runtime state (with an EMX compatibility
case), not an ownership record. E820 usable RAM and a ceiling alone are
not proof of a reservation. Do not guess an address above the reported
ceiling or write through a mapping without a separate owner.

The owner is now [VCPIOWN.COM](../fixtures/ath5k-page-owner/vcpiown.asm),
a separate DOS boot stage. It uses Jemm's public V86 VCPI interface, not
the private VMM table pointer (the pinned JLM ABI does not expose that
pointer). It creates its receipt with fail-if-exists before requesting
one frame. Jemm marks the frame used in the pool; no DE05 is issued when
the program exits. Run it only once per disposable boot in fixed scratch
space; never delete the marker or accept a partial receipt to retry a
failed run. The host-only Rust owner model exercises the expected
one-shot contract; it is not linked to this DOS program.

The address is chosen at boot. The reviewed coordinator must pin the owner
binary and collection path, and collect a complete receipt with the exact
fresh boot nonce before running a fixture. Neither bytes nor checksum
from the fixture can pin the expected address.

The source-only rehearsal now maps that independently held frame through
`_PageCommitPhys`; it checks the exact v5.87 PTE and VDMAD address before
writing, and both around readback. It does not fall back to a fresh
`_PageCommit` allocation. The [offline binding checker](../scripts/check_jemm_fixture_binding.py)
checks the externally trusted owner digest and same-boot receipt, then
compares two observations against that address; it rejects both a changed
receipt and a fixture that reports a different but internally consistent
address. It does not itself authenticate the observation channel or prove
effective cache type. Successful mapping does not qualify DMA.

[The isolated QEMU smoke](../scripts/test-vcpi-owner-qemu.sh) boots pinned
FreeDOS and Jemm v5.87 from a disposable floppy and exercises the good path,
invalid nonce, second invocation and a boot without VCPI. It has no NIC or
driver fixture. The lab smoke passed: the Jemm-enabled boot recorded one
4 KiB allocation at `0x00152000` (VM observation, not a target pin); replay
and invalid nonce were refused, and missing VCPI emitted no usable receipt.
The optional second stage now loads `MEMREH.JLM` in the disposable VM.
The dedicated emulator client relays the separate boot owner's receipt to
the host; only after verification does the host send the same boot's
address to the rehearsal. It has no NIC, CardBus or transfer code.

**Historical refusal, without pre-bind correction:** the VM observed
`0x00152607` for its frame `0x00152000`, rather than `0x00152603`.
The [reservation code](https://github.com/Baron-von-Riedesel/Jemm/blob/v5.87/Tools/JLOAD/VMM.ASM#L1534-L1541)
seeds the USER bit, and
[`_PageCommitPhys`](https://github.com/Baron-von-Riedesel/Jemm/blob/v5.87/Tools/JLOAD/VMM.ASM#L1740-L1750)
preserves that byte. The uncorrected resident refused before test writes.

**QEMU pass with unmodified stock Jemm v5.87:** the new resident changes
exactly `0x206` to `0x202` on its freshly reserved, aligned, non-present
system PTE. Any other starting value is rejected before writing to the PTE.
It reads the change back before binding the independently reserved frame
and still checks exact supervisor-only flags and VDMAD translation before
touching the frame. There is no transient present user mapping. This is a
direct PTE operation limited to the pinned allocator contract, not a general
VMM API or a live permission change.

In the owner-first QEMU run, MEMREH read back the complete 4 KiB test page;
both snapshots showed `0x00152663` (supervisor, with accessed/dirty set)
and translated to the owner's frame `0x00152000`. A second rehearsal call
and JLOAD detach were refused. The VM address is **not** a hardware pin.
There was no NIC, CardBus access, bus mastering, or DMA.

Build the opt-in module with `sh fixtures/ath5k-dma-resident/build.sh`
and run `sh scripts/test-vcpi-owner-qemu.sh out/dma-memory-rehearsal`.
`--expect-stock-refusal` is reserved for the **uncorrected** resident from
`ea676b7`, not the current build. The QEMU client is not a target client.
The separate target DOS client and binary protocol passed the QEMU
`--target-package` smoke. See the [coordinator contract](memory-rehearsal-coordinator.md)
for the fixed adapter, approved disposable boot and private evidence
still required for formal use. A later DynaBook memory-only diagnostic
is [recorded separately](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7445316785);
no completed fixed-adapter review is recorded, so it cannot satisfy qualification.

## Preparation-only checkpoint

The read-only PXE preflight reached FreeDOS on the target and the BIOS saw
the ToPIC bridge, but did not enumerate the AR2413. It did not power the
socket, start a driver or run DMA. It is not the wired coordinator profile
and cannot serve as its PCI baseline. The archived
[standalone C1–C3 result](wireless-qualification.md#physical-c1c3-pass-c4-diagnostic-follow-up-2026-11-29)
already observed the powered AR2413 with the bridge and child command both
`0002` (memory decode only). Do not repeat that earlier experiment just to
establish feasibility or reuse the consumed Gate D artifact.

The fresh test candidate must stop at a distinct prepare-only checkpoint
before attempting transfer. After the reviewed profile, firmware and matched
baseline checks, capture its active PCI state while the endpoint is visible
and before any engine start. The [offline saved-capture verifier](../scripts/check_cardbus_prepared.py)
checks the pinned slot-zero path, bridge and endpoint identity, exact
memory-only commands and disabled sibling decode. It rejects missing,
duplicate or malformed evidence. It checks neither the write history nor
engine state, physical locks, DMA safety, or cleanup; the adapter must verify
those separately, restore against its own preflight capture, and retain the
interlock if restoration is uncertain. There is no live or reusable command
order in this document.

### Separate DOS preparation candidate

The opt-in `crates/ferric-cb-provider/build.sh --prepare-only` build produces
`CBPREP.JLM`, `CBSTART.COM`, `CBSTOP.COM`, and `PCIEVID.COM` under
`out/cardbus-prep`, outside the normal artifact and boot image. The variant
keeps the broker/rollback path but replaces the post-power forwarding
reassert with a read-only window and command check. It does not use the
C4.12 command-6 path to get a positive response. CardBus config-space
enumeration is allowed; child MMIO, driver attachment, engine start, and
operational bus mastering are not. On cleanup only, the existing snapshot
code may restore the original firmware command word **after** the socket is
off and its assigned windows are removed. The saved raw PCI report is this
candidate's evidence; it is not the future locked DMA allocation report.

CBPREP uses the same provider ID (FD09) so the checked clients can reach it.
Treat it as a mutually exclusive substitute in the test-only session, never
load it alongside CARDBUS, ATH5K, or FERRIC. A failure to enumerate with that
bridge policy is a useful stop result, not authorization to revert the
safety constraint. The private coordinator still needs fresh file pins, an
exact profile/baseline and independently reviewed staging and cleanup.
This build cannot exercise the transfer path.

**Hardware result:** The fixed wired Profile 8 PCI-only run
[47554040755](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7443242775)
reported `prepared-memory-only` (both commands `0002`) and verified
restoration. Capture digests were checked and the interlock cleared. The
artifact is consumed. This run did not allocate DMA memory or start the radio
engine; it does not qualify the new buffer backend or a transfer.

## Proposed bounded measurement, after independent review

Use the known matched PCI baseline, check it again immediately before hardware
access, and do the smallest bidirectional radio fixture first. Use hard
limits for bytes, submissions, and wait time. Identify the exact standalone
module and distinguish actual descriptor progress and wireless frame counts
from any wired control transfer. Compare independent source/destination
hashes, bounds guards and error counters for both directions. Escalate to a
single larger pair only in a later reviewed order if the small fixture passes.
Keep raw results private. Stop on any mismatch, link/control loss, descriptor
anomaly, guard change or unknown state; retain ownership and interlock.

**Pass wording:** the tested standalone TX/RX path transferred the verified
payloads on this hardware in this one session. No throughput claim, no
evidence that the final posted write drained before release, and no normal
unload, hot removal, or standalone DMA qualification. The coordinator may
not treat the test session as restored just because its last command
succeeded. The private coordinator must record a distinct
`completed_expected_pending_recovery` outcome only for a verified transfer and
verified stop, with the artifact consumed, claims retained, and the durable
interlock still active. It never reports `cleanup_verified` for this outcome.
An uncertain stop is not an expected successful ending. After evidence collection, the owner performs the separately
reviewed cold recovery; the coordinator verifies a fresh boot and baseline
before another hardware action. If containment, control, or recovery cannot
be demonstrated first, do not dispatch.
