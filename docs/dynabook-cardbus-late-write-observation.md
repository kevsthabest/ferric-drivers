# DynaBook CardBus late-write test: the observation method

**Status: design for review. This completes the observation contract in
[dynabook-cardbus-late-write-test.md](dynabook-cardbus-late-write-test.md)
with a concrete method using only the setup that already exists on the
machine. It builds nothing, dispatches nothing, and requests no boot.
The DMA-enabled fixture itself remains a separate, later step.**

The base specification leaves one prerequisite open: a reviewed
observation method that can distinguish a CardBus write being accepted
from that write becoming visible to the CPU, binding three events —
earlier write accepted, candidate read completes, destination
visibility — in an established order. This document is that method.

## Available setup (and what is not used)

- The test fixture running locally on the target, extending the
  [RAMSNAP](../fixtures/ath5k-ramsnap/) snapshot pattern. AGENTD plays
  no part in the observation itself; it is at most transport for
  staging and record retrieval, outside the timed region.
- The AR2413's own registers through the live uncached route C4.12
  established, including the live SREV value the candidate read must
  return.
- The device's receive bookkeeping (interrupt/status state) as the
  acceptance witness, detailed below.
- The controlled peer on the isolated link, used only to originate the
  single tagged frame. The peer's testimony binds transmission, never
  acceptance, and is not evidence on its own.
- The on-target PM timer, used only as a coarse expiry bound for the
  visibility watch (orders of magnitude beyond any bridge drain time),
  never as an event timestamp.

No external instrument, no new clock, no purchase. If this method is
judged insufficient, the test is not dispatchable with what exists —
that is an acceptable outcome of this review, stated in advance.

## The method: causal order in one instruction stream

No clock orders the events. A single fixture thread produces them in a
sequence where each step causally follows the previous one, and the
snapshots are taken at the exact points the verdict turns on.

1. **Arm.** Verify the reserved destination holds the pre-transfer
   sentinel (baseline snapshot, as in RAMSNAP). Confirm engine idle and
   child isolation per the reviewed stop path. The peer is instructed
   to send exactly one tagged frame (two changing markers, length, and
   receipt identity, per the base specification).
2. **Acceptance witness.** Poll the device's receive status — *not*
   the destination — until the device reports the trial frame
   received. At that moment the device has completed its side of the
   transfer: the DMA write has been issued into the bridge path. The
   number of status polls is recorded; see the side-effect disclosure
   below for why the count is kept minimal and why it matters.
3. **Pending snapshot.** Immediately take the first destination
   snapshot. If it still shows the sentinel while the device reports
   the frame received, the write is *demonstrably pending at read
   start*: accepted upstream, not yet CPU-visible. This is the
   contract's positive-case precondition, established without a clock.
4. **Candidate read.** Perform the candidate AR2413 register read
   exactly as the production driver would perform it as a release
   witness, through the uncached route. Record its returned value; a
   value other than the expected live SREV stops the trial as invalid.
5. **Completion snapshot.** The instant the read returns, take the
   second destination snapshot. This snapshot — not a later one — is
   the measurement at completion the base specification requires.
6. **Visibility watch.** Continue snapshots until the tagged write is
   fully visible (all markers, length, and payload consistent) or the
   coarse PM-timer bound expires. Expiry without visibility is
   stopped/invalid, never a pass.

RAMSNAP's three slots map directly: baseline = step 1, first = step 3,
later = step 5, with the watch of step 6 as additional later slots. The
fixture variant this requires is a snapshot-count change inside the
test's own fixture, not a new framework and not a production change.

## Verdict mapping

- **Late write observed.** Step 3 or step 5 shows the sentinel for a
  write the device already reported received, and step 6 shows the
  tagged write arriving. The candidate read returned while an accepted
  write was still not CPU-visible. Reject the read as a safe release
  witness.
- **Observed ordered, one trial.** Step 3 proves the write was pending
  at read start and step 5 shows it fully visible at completion.
  Evidence for this trial only; the allocation is retained and no
  production approval follows, per the base specification.
- **Inconclusive.** Step 3 already shows the write visible (nothing
  was pending when the read began — the trial tested nothing), the
  tagged bytes never resolve into a consistent frame, or the poll
  record is incomplete. A successful transfer alone is not a pass.
- **Stopped / invalid.** Wrong SREV, failed isolation, sentinel
  disturbed before arming, or any guard from the base specification.

## Side effects, disclosed as the contract requires

- **Status polling crosses the bridge and may drain posted writes.**
  Each status read is a bridge transaction and could help the very
  write under test land sooner. The bias acts *against* observing
  lateness: a late-write verdict survives it, because the write was
  still not visible despite the polling. An ordered verdict is
  weakened by it — one more reason it stays one-trial evidence. The
  poll count is recorded in the trial record, kept to the minimum the
  acceptance check allows, and no device read other than the candidate
  read itself may occur between the pending snapshot and the
  completion snapshot.
- **Destination snapshots do not cross the bridge.** They are host-side
  reads of coherent memory and cannot drain the bridge's buffers. They
  rely on the platform's DMA coherence (bus-master writes snoop the
  CPU caches on this chipset), consistent with the saved mapping
  review; the fixture review must confirm that reliance explicitly,
  because a sampling route that bypassed coherence would invalidate
  step 5.
- **The candidate read is the production candidate, unmodified.** The
  method adds no flush, delay, or extra read around it; any of those
  would test a different witness than the one the driver would use.

## Bench gate, satisfied offline

The base specification requires showing the setup can distinguish an
intentionally late synthetic arrival from arrival before completion
without disturbing the hardware path. That distinction lives entirely
in the verdict logic above, and it is exercised offline: the RAMSNAP
controls inject the transition at each contract position (visible
before the first snapshot, between first and later, absent, partial),
and PR #37's synthetic ordering model covers the corresponding
schedules, including the stale-marker and wrong-endpoint refusals. The
live fixture adds no verdict logic beyond what those controls already
exercise; it adds only the device interaction that produces a real
arrival.

## What this method cannot establish

- **No lag duration.** The verdict is ordinal — not visible at
  completion, visible by a later snapshot — with no microsecond figure
  attached. Nothing in the production decision needs one: a release
  witness is either safe at completion or it is not.
- **The ordered verdict cannot be strengthened by repetition of
  method alone.** The residual possibility that status polling drained
  the write before the candidate read is mitigated by the poll
  discipline, not eliminated. If review judges that residual fatal,
  clean trials honestly report inconclusive rather than ordered, and
  the method still yields rigorous rejections.
- **One trial, one configuration.** Slot 0, the DWL-G630 Rev C2, the
  documented bridge path, the reviewed profile. Nothing generalises
  beyond them without a new review.
