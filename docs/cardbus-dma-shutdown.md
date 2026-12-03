# Gate D: AR2413 DMA shutdown evidence

Status: review draft, offline only. Do not enable child DMA or stage this
as a hardware test order. The pinned [C4.12 profile 8 result](https://github.com/kevsthabest/ferric-drivers/issues/13#issuecomment-7387999206)
qualified slot-zero activation, SREV through both mappings and restoration
with the child memory-only. It did not exercise a device-initiated write.

## Three separate checks before releasing memory

| Check | Required evidence | Not sufficient |
| --- | --- | --- |
| Engine idle | Stop submissions/callbacks, mask and verify interrupts, and obtain valid RX idle and TX disabled **and pending count zero** observations. Inventory every queue that can be active; if only queue 0 is supported, verify the others are inactive or refuse. Capture raw observations and timeout stage. | A disabled TX queue bit alone. An all-ones read, a disappearing endpoint, or a timer timeout is a failure. |
| Child isolation | Verify the identity and read back child bus-master disabled after stopping. Keep bridge forwarding available for the engine observations; treat bridge shutdown/restoration as a separate phase. Do not conflate the bridge command from C4.12 with child bus-master permission. | A successful configuration write or the absence of interrupts. |
| In-flight writes complete | A reviewed, revision-specific hardware completion mechanism for the endpoint-to-host path, with evidence that it covers writes already accepted by the bridge and host. A suitably placed independent trace can corroborate the mechanism when it observes both completion at the destination and a known earlier transfer. | Child BME readback, clearing the bridge write-buffer enable bit, a fixed wait, a same-device flush of CPU writes, or unchanged canaries alone. |

Engine idle and isolation are necessary; neither proves completion at
host memory. The pinned Linux [ath5k TX stop implementation](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/ath/ath5k/dma.c#L188-L253)
checks pending frames separately from the queue enable bit. Ferric's
[shared engine helper](../crates/ferric-ath5k/src/engine.rs) reads the
[QCU status registers](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/ath/ath5k/reg.h)
and requires valid TX-disabled and zero-pending observations. Ferric
owns Q0 only; unexpected activity on Q1–Q9 fails the check without
clearing descriptors. The upstream sequence is comparison material,
not a platform drain guarantee. The Linux [device-I/O documentation](https://www.kernel.org/doc/html/latest/driver-api/device-io.html)
describes readback for posted writes *to* a device. That does not by
itself establish completion for transactions *from* this card.

The repository's Toshiba ToPIC97 family register specification names
Bridge Control bit 10 **Write Buffer Enable**, but the field description
does not give an empty or completion indication. This is family-level
material, not proof for the SS2000M bridge's exact revision. No qualified
completion witness has been identified for the actual card, bridge and
host path. The [resident adapter](../crates/ferric-ath-provider/src/dma_platform.rs)
keeps `DRAIN_QUALIFIED` false; its timer is not qualifying evidence.

## Retain on uncertainty

Keep the DMA allocation locked, the mapping available where validated,
and the CardBus consumer and broker claims pinned when any step fails.
No restart, unmap, detach, force-unload, buffer reuse or auto-retry after
an uncertain stop. Report the first failed phase. Report child isolation
separately only when evidence exists: production `isolate()` returns a
single combined child-isolation and drain verdict. Any recovery is
explicit and separate.
The physical stop policy is still a design input, not a change to the
existing C4.12 coordinator order.

The [lease tests](../crates/ferric-ath5k/src/dma_lease.rs) model two
independent states: child mastering cleared but drain not established,
and confirmed isolation/drain. Before start, missing drain evidence
must stop before memory is locked. During shutdown, it must keep the
exact lease locked even after a clean engine stop and child command
readback. These tests prove software lifetime handling only.

## Next acceptance work, in order

1. Offline engine regressions cover TX disabled with pending frames,
   unexpected active queues, stuck RX, and invalid MMIO. They verify
   that the shared TX helper does not clear descriptors before valid
   engine-idle evidence. This does not qualify silicon behavior or
   substitute for transport completion.
2. Find a documented completion witness or a feasible independent
   instrumentation method and review its blind spots. A CardBus-side
   trace alone cannot see writes buffered on the host side; a memory
   canary can reveal corruption but cannot prove no write remains in
   flight. Record negative controls and how the witness would detect a
   transfer; without adequate evidence, stay closed.
3. Only after separate review and explicit authorization, prepare an
   isolated qualification order. Keep the first observational
   campaign's DMA allocation quarantined through controlled recovery,
   even if observations look clean. Do not authorize normal live
   release, repeat attempts, or deploy to a working profile on the
   strength of that first observation.
