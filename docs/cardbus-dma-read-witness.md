# Gate D: candidate PCI read-completion witness

**Decision: investigate, do not authorize.** A fresh, ordered CPU read that
actually completes at the ATH5K endpoint is a plausible way to order
earlier device-to-host posted writes. It is not yet a qualified witness
on the SS 2000M. This note changes neither DMA gate, requests no hardware
run and does not prescribe a boot-profile change.

## Why this candidate is different from a delay

The [PCI Local Bus Specification, rev. 2.2, §3.2.5.2, pp. 42–43](https://ptacts.uspto.gov/ptacts/public-informations/petitions/1558580/download-documents?artifactId=IyyZQKcfYT8gXazynuMmIaVBY0gt45r7_SPJKd0TOTpwCucceXDpHXU#page=63)
describes two directions of ordering across a compliant bridge. A read
request orders earlier writes traveling with the request; its completion
orders writes already posted on the far side and traveling back with the
result. For a **CPU read of the endpoint BAR**, the read result and the
card's earlier DMA writes travel toward the host. That second rule is the
reason to investigate this read. It is not simply readback of a CPU
write to the device. The [Linux device-I/O guide](https://docs.kernel.org/driver-api/device-io.html)
makes the same distinction for PCI I/O reads and warns about relaxed
accessors. Neither source establishes that a given DOS volatile load
is an ordered bus transaction on this hardware. Conventional PCI/CardBus
has no PCIe Relaxed Ordering attribute for this completion; compliance in
the active bridge mode is still an assumption. If the M1644 uses a delayed
transaction for this access, verify the ordering of its delayed read
completion as well as its posted-write policy. Advertised support for
delayed transactions does not identify how this read is actually handled.

For the proposed path, the read result must not overtake pre-existing
writes at either the CardBus bridge or the host bridge. The required
endpoint is **CPU-visible coherent memory for the owned DMA range**:
no older write may appear after the witness and overwrite reused memory.
This is the specific candidate left open by the [shutdown contract](cardbus-dma-shutdown.md),
which excludes ordinary CPU-write readback as proof by itself. That is
not a claim about the exact cycle a DRAM cell changes. A write
still inside the device, a write accepted after the relevant read
completion, or an unobserved transfer on a bypass path is outside this
argument.

## What the Dynabook evidence does and does not establish

| Link | Evidence | Open question |
| --- | --- | --- |
| Slot zero / Toshiba 1179:0617 rev 32 | [Pinned PCI inventory](../crates/ferric-cardbus/src/dynabook.rs) identifies the ToPIC100. The Toshiba [ToPIC97 register reference](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/datasheets/toshiba-topic97-register-spec.doc) describes Write Buffer Enable, not a completion status. | Obtain exact-model ordering documentation or independently validate that the read completion cannot overtake earlier accepted upstream writes in the active bridge mode. Do not infer this from the buffer-enable bit or alter it for this slice. |
| ALi 10B9:1644 rev 01 host bridge | The [ALi/Trident M1644 product brief, p. 1](https://device.report/m/eadba6cfbe469d681b85fd273015f84c45decef951489175e30bb471b4f61e2b.pdf#page=1) claims PCI 2.2 compliance and describes delayed transactions and a programmable posted-write flush policy. | The brief does not specify the policy selection, errata or coherency behavior for this BIOS and chip stepping. Do not infer a register address from a sibling chipset. Establish how host acceptance becomes coherent visibility for this allocation. |
| AR2413 endpoint and DOS mapping | [Formal C4.12 profile 8](https://github.com/kevsthabest/ferric-drivers/issues/13#issuecomment-7387999206) observed SREV 0x78 through both mappings with child mastering off. The [resident accessor](../crates/ferric-ath-provider/src/registers.rs) is a volatile load. SREV is a candidate for a stable read on the actual BAR, not a qualification result. | Prove the runtime mapping has the correct effective memory type and no cached, prefetched or substituted result. Validate live identity, BAR, bridge window, forwarding and socket state. A successful value or present PTE in a DMA-free run is not proof of ordering under load. |

The [resident adapter](../crates/ferric-ath-provider/src/dma_platform.rs)
leaves `DRAIN_QUALIFIED` false; the [CardBus service](../crates/ferric-cb-provider/src/lib.rs)
also refuses DMA enable. The existing composite `isolate()` result is
fail-closed but cannot say whether only the child disable succeeded.
The proposed witness would need a distinct observation, not a timer or
a renamed version of that bool.

## Offline mapping audit and platform identity

The [fixed resident BAR path](https://github.com/kevsthabest/ferric-drivers/blob/5be0e4f25df97a82c54272ef10c8f313f17bb0e9/crates/ferric-ath-provider/src/lib.rs#L62-L95)
maps the full child BAR for ordinary access; the diagnostic can also
map the SREV page separately. The [shared mapping stub](https://github.com/kevsthabest/ferric-drivers/blob/5be0e4f25df97a82c54272ef10c8f313f17bb0e9/crates/ferric-ath-provider/asm/ath_jlm.asm#L75-L106)
uses Jemm's system page reservation and physical commit, passing
`PC_MMIO_FLAGS=0x40120000`. Historical [C4.10d MAPLOCAL evidence](../handoff.md#c410d-completed--c411-research-gate)
includes full-window and separate SREV-page entries `F7D04417` and
`F7D04617`: both target physical frame `F7D04000`, with PCD set and
PWT and PAT clear. These observations support the intended mapping
but do not prove the Pentium III's effective memory type. The
[Intel system programming manual](https://www.intel.com/content/dam/www/public/us/en/documents/manuals/64-ia-32-architectures-software-developer-vol-3a-part-1-manual.pdf#page=429)
requires interpreting page flags with PAT and MTRRs. The existing
records cannot replace a capture of the effective type and proof that the
candidate access traverses the endpoint. C4.10d was a failed-forwarding
case even with those valid entries; C4.12 was a working, DMA-free control.

Any future qualification applies to the named hardware revisions,
firmware and active settings together. Record the BIOS version and
relevant setup state, Jemm version, effective BAR mapping, and the
known bridge/host ordering controls or other independently verified
evidence of the policy. Pin identified control fields against a reviewed
baseline; do not substitute an unrelated known register or a guessed
field. BIOS/setup drift invalidates the qualification until those
conditions are re-established. [Linux's ToPIC quirk](https://github.com/torvalds/linux/blob/v6.12/drivers/pcmcia/topic.h#L123-L151)
disables write buffers on early ToPIC95 for a different failure; it
does not establish or change the ToPIC100 rules.

## What to review before considering an experiment

1. Audit the actual Jemm/PTE, PAT (where present) and MTRR mapping
   attributes and the host aperture. The read must be fresh, reach the
   owned AR2413 BAR, and happen **after** submissions and callbacks have
   stopped, RX/TX idle has been verified, and child bus mastering has
   been observed off. Preserve the powered socket, mapped child BAR and
   bridge forwarding for the observation. On the pinned card require the
   same fresh read to return live SREV `0x78` along the confirmed endpoint
   path. Any other value, all-ones/abort, or a stale result fails. The
   expected value is an identity/path check, not evidence of DMA drain.
   A bridge-local read, configuration/command read alone, or IRQ does
   not stand in for the endpoint read.
2. Review exact ToPIC100 behavior and the M1644 host path under the
   captured BIOS setting. If documents are unavailable, assess a
   measurement that distinguishes CardBus acceptance, upstream PCI
   forwarding, and coherent host-memory visibility. A CardBus-only
   trace misses the host queue; even acceptance on primary PCI is not
   by itself proof of CPU visibility. The instrumentation must identify
   a known preceding transfer and correlate it with the actual
   endpoint-read completion. If it cannot distinguish those boundaries,
   mark the observation inconclusive.
3. Design negative controls offline first: no known transfer, stale or
   wrong-path read, invalid identity or read, any accepted write visible
   only after the proposed witness, and loss of visibility at either
   observation point. The old non-forwarding result can exercise
   wrong-path rejection using existing captures or offline models; it
   cannot show that the witness detects a late write. Do not create a
   broken-forwarding state with DMA possibly outstanding. An unchanged
   canary or a clean run in which no write was outstanding is not a
   positive result. Test the lease
   verdict with an ordering model if useful, but do not substitute
   simulation or QEMU for silicon evidence.
4. Only after review and separate authorization could an isolated
   qualification order use a quarantined allocation. On uncertainty,
   keep the allocation and ownership pinned for controlled recovery.
   An initial observational result must not automatically authorize
   ordinary unlock, repeat attempts, or a normal-profile deployment.

**Next deliverable:** verify effective mapping attributes and locate a
ToPIC100/M1644 ordering source or confirm whether a suitable
host-visible observation is feasible. No DMA enable, boot-time change, hardware order or runtime
code change is part of this note.
