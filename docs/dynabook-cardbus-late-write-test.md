# DynaBook CardBus: one-shot late-write test specification

**Status: ready for offline review and rehearsal. Not ready to build or
dispatch a DMA-enabled DOS fixture.** The outstanding prerequisite is a
reviewed observation method that can distinguish a CardBus write being
accepted from that write becoming visible to the CPU. Nothing here changes
the DMA guards or requests a boot.

## One question

On the SS 2000M, can the candidate Atheros register read return while a
known earlier write is still on its way to CPU-visible RAM? Use only
slot 0, the DWL-G630 Rev C2 (AR2413), and the documented ToPIC100 / ALi
M1644 path. This is one transfer observation, not a throughput run or a
test of every kind of shutdown. An observed late write rejects the
candidate. One clean observation, even a valid one, does not qualify
releasing memory in the production driver.

The existing [C4.12 result](https://github.com/kevsthabest/ferric-drivers/issues/13#issuecomment-7387999206)
already establishes card detection and clean restoration without DMA. The
[saved mapping review](dynabook-standalone-wifi-status.md#saved-evidence-replay-what-is-already-settled)
already establishes uncached SREV mappings in the recorded DMA-off run.
Do not repeat either test just to open a new order. Neither establishes
write completion under DMA.

## Single isolated trial

1. Match the exact machine, slot, firmware settings, and reviewed DOS/Jemm
   profile. The known-good Ferric profile and installed boot menu stay
   unchanged. No second DMA-capable CardBus client. Prepare a console
   recovery route that does not depend on this Wi-Fi link.
2. Use a **separately reviewed test-only fixture** with its own verified,
   pinned DMA ring and destination storage. Obtain the allocation fresh
   from the actual boot, prove the ring and all device-accessible buffers
   fit inside it, and log the pre-transfer sentinel and ownership. Do
   not hard-code or reuse a historical physical address. Keep the region
   reserved for the entire boot. The normal production driver does not
   gain a test switch or an override.
3. On an isolated link, allow one identifiable inbound frame from the
   controlled peer into the reserved region. Its two changing markers,
   length and receipt identity distinguish this frame from old data;
   bind the observed write to its actual address range and data. A reply
   from the peer alone is not evidence that any write reached the bridge.
   Capture the receive payload and associated descriptor/status writes;
   markers identify the trial but do not represent unobserved writes.
4. Stop submissions, confirm the engine-idle and child-isolation
   predicates in the reviewed stop path, and keep the endpoint powered,
   forwarded and mapped for the candidate read. Record its actual
   completion and expected live SREV value, not an AgentD reply time.
   Use the approved observation method to compare that completion with
   visibility of the tagged prior writes. A later CPU read must not be
   silently treated as a measurement at completion.
5. End after a single observation or on the first guard, timeout,
   capture, link or ownership failure. Preserve the raw records and keep
   the allocation and ownership retained even on an apparent pass. No
   buffer reuse, force unload, retry, routine interlock clearing, or
   automated reset. Recovery is separate and operator-supervised, using
   the existing rules. Do not touch the laptop in this PR.

## Observation contract and verdicts

A usable observation must bind the same boot, fixture, allocation and
frame, and place these events in an independently established order:

| Event | What must be observed |
| --- | --- |
| Earlier write accepted | The exact device write was accepted upstream before the fresh endpoint read completed; for the positive case, show it was still pending when the candidate read began. |
| Candidate read completes | The read actually completed at the expected AR2413, reached through the live uncached route, with the valid SREV response. Capture its host-facing completion, not issuance, mere endpoint identity, or a DOS/AgentD timestamp. |
| Destination visibility | The final bytes of the same write were observable in coherent memory by the CPU, with a defensible bound relative to completion. A trace ending at CardBus or primary PCI acceptance is insufficient. An observation method must disclose whether it itself drains, bypasses or reorders the path. |

Use causal ordering where the observation proves it; otherwise preserve
bounds. If the bounds overlap such that the ordering can flip, report
inconclusive. Do not break the ordering in live hardware to manufacture
a negative control.

| Result | Rule |
| --- | --- |
| **Late write observed** | An independently identified, already accepted tagged write is proven not yet visible at read completion and visible later, or is directly observed becoming visible strictly after completion. Reject the read as a safe release witness. |
| **Observed ordered, one trial** | A known earlier write was demonstrably pending at read start, all attributable writes in scope were captured, and visibility is proven no later than read completion. This is evidence for this trial only. Still retain the allocation; no production approval. |
| **Inconclusive** | No known pending write; only an after-the-fact software snapshot; indistinguishable event order, incomplete visibility trace, observation side effects, or unmatched payload. An unchanged canary or a successful transfer is not a pass. |
| **Stopped / invalid** | Wrong endpoint, mapping, boot, or allocation; failed isolation; loss of control; corrupt or inconsistent evidence. Retain and stop. |

## What is ready now

- The [RAMSNAP offline fixture](../fixtures/ath5k-ramsnap/) rehearses three
  bounded snapshots and the synthetic early, late, unchanged and partial
  controls. It has no hardware path, is not a full RAM dump, and cannot
  close the live observation or DMA release gate.

- Reuse [PR #37's synthetic ordering model](https://github.com/kevsthabest/ferric-drivers/blob/020109bc0ea4f5617947b7afbf0325c79f98a0e4/scripts/model_gate_d_visibility.py)
  for offline controls: ordered data, data arriving between the witness
  and first CPU sample, and data arriving after that sample. Include the
  absent independent observation, stale marker, and wrong-endpoint
  refusals. **Offline rehearsal: all 10 tests passed, covering the 12
  valid schedules.** Its outcomes are synthetic, not a live hardware verdict or
  proof that a trace includes every attributable write.
- Reuse the quarantined ownership/retention design and fixed-payload
  groundwork in [PR #39](https://github.com/kevsthabest/ferric-drivers/pull/39).
  Its memory-only rehearsal did not exercise DMA and the old order
  and allocation cannot be reused. Do not create a second framework.
- **Review/bench gate:** identify the exact available observation setup
  and show it can distinguish an intentionally late **synthetic** arrival
  from arrival before completion, without disturbing the relevant
  hardware path. If the only available setup is AGENTD plus a DOS
  memory sample, this test is not dispatchable. No purchase, new clock
  work, runtime code, fresh order, or boot is part of this draft.
