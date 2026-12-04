# DWA-130 E1: fail-closed EHCI async retirement

This is the next offline provider slice after [U0](dwa130-e1-u0.md).
The new portable gate and register adapter are not installed in the
resident EHCI driver. The working storage, ATH5K and boot paths are unchanged.

## What the gate proves, and what it does not

The current resident scheduler can return transfer completion even if its
unlink wait did not see Interrupt on Async Advance (IAA). Transfer/transaction
completion and safe reuse of a descriptor arena are separate outcomes.
Use the retirement protocol in [Intel EHCI §4.8.2][intel] and its
[1.1 register clarification][addendum] for the new opt-in provider.

1. Reserve the arena before writing descriptors. Reject an owned arena,
   missing/faulted observations, a stopped schedule or a doorbell already
   pending.
2. Publish the async list without the old queue head. The caller must
   establish the memory/ordering contract before reporting this step done.
3. While the doorbell is idle, clear stale IAA using only its W1C bit and
   observe it low before ringing once. Do not conflate the old IAA with a
   new acknowledgement.
4. Wait for a fresh IAA and a deasserted doorbell. After clearing this
   indication, require a usable schedule observation with IAA low before
   returning the arena to free state. Doorbell idle without the new IAA is
   not sufficient. The optional register adapter preserves other status
   flags and rejects missing or fatal-controller observations.
5. If any required step cannot be observed before the caller's deadline,
   retain the arena and its gate state. Poll the same state later; do not
   retry the transfer, ring a second doorbell, or release the USB lease
   merely because a timeout elapsed.

The provider must keep exactly one durable gate per arena, serialize it
against schedule reset and detach, and ensure interrupts do not consume
its acknowledgement. Do not construct a fresh gate to recover ownership.
A controller reset/halt recovery, independent proof for a stopped
controller, and any controller-specific erratum handling are out of scope.
A mock proves the stated algorithm only, not the NEC controller's
conformance or the eventual hardware adapter's unlink ordering.

## Handoff

- {completed} Gate, register adapter and host tests for stale, absent or late
  acknowledgement, invalid samples, failed unlink, and W1C scope.
- {open} Bind the gate to provider-owned descriptor memory and the actual
  ordered unlink in an opt-in path. Fault-inject in a simulated provider:
  a completed transfer without IAA must not allow buffer reuse or lease
  release. Keep the existing EHCI/MSC and ATH5K paths unchanged.
- {blocked} No DynaBook testing or adapter activation while ATH5K is still
  running. First separately approved step remains identity-only.

[intel]: https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/ehci-specification-for-usb.pdf#page=83
[addendum]: https://www.intel.com/content/dam/www/public/us/en/documents/technical-specifications/ehci-v1-1-addendum.pdf#page=10
