# DWA-130 E1: opt-in EHCI buffer ownership

This is the next offline step after the [retirement gate](dwa130-e1-ehci-retirement.md).
It uses the existing gate and controller register model, not a new USB
controller implementation. Nothing is connected to the shipped EHCI,
mass-storage, ATH5K or boot paths.

## Contract

- The arena holds a stable mapped descriptor/buffer allocation and one
  broker lease, including an interface generation. It reserves before
  descriptor preparation and remembers the controller schedule's identity.
  A wrong lease or incorrectly substituted schedule cannot feed it a
  completion witness.
- Completion, stall, and timeout all go through the same retirement gate.
  A publication error is ambiguous until retirement, not a reason to
  reclaim storage. Impossible transfer length is saved as a fault, not
  delivered as success.
- Before the gate confirms a fresh async-advance acknowledgement, neither
  descriptor preparation, data collection, nor the USB lease-release
  callback is reachable. After acknowledgement, collect the saved transfer
  result before handing the interface back. A failed broker release also
  blocks another transfer. Dropping an owned arena deliberately leaks
  storage instead of freeing memory the controller might still access;
  normal code retains the arena and its recovery state.
- One future physical adapter must supply the ordered publish/unlink
  operations, exclusive MMIO ownership, stable allocation, validated
  completion lengths and bounds, and unique schedule/lease identities.
  Interrupts must not clear the acknowledgement behind the gate's back.
  The no-ack regression uses a fake schedule and broker; it is not evidence
  about the NEC controller or Jemm/VDMAD memory ordering.

## Handoff

{completed} Host simulation shows that transfer success without a fresh
acknowledgement does not permit data copy, descriptor reuse, or broker
release. Late acknowledgement retires without a second doorbell. Tests
cover uncertain publish, schedule/lease substitution, bad byte counts,
failed release and attempted destructor cleanup.

{open} Wire the ordered physical publish/unlink adapter and real lease in
an isolated opt-in provider. Keep its DMA buffers and existing USB/MSC
buffers separate unless exclusive scheduling, cancellation and cleanup
are established. Build and emulate this adapter before using hardware.

{open} First DynaBook probe is identity-only after coordinated bench
handoff: record the actual USB ID, speed and device/configuration
descriptors using verified enumeration. No vendor sends, firmware load,
scan, packet publication or existing boot-profile changes in that check.
