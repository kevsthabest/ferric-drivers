# Gate D: host visibility observation (offline proposal)

**Status: model only. Not a hardware runbook. Keep `DRAIN_QUALIFIED=false`.**
The [live cache capture](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427391617)
established effective UC for the measured mappings, not bridge ordering.
[The offline bridge review](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427611983)
did not establish a completion guarantee from ToPIC100 through M1644.
The clear POSTEN bit is a configuration observation, not enough to rule out
buffering anywhere on the path.

## What the model checks

`python3 scripts/model_gate_d_visibility.py -v` evaluates all six placements of
two independently visible synthetic writes relative to the endpoint-read
checkpoint. A fresh trial token must be absent before the trial, the endpoint
identity at the checkpoint must be valid, and both token words must be visible
at the checkpoint. Eventual arrival does not repair a failed checkpoint.
Controls cover late and partial visibility, stale data, invalid identity,
misordered evidence, and a later change. No result qualifies DMA.

## What a bench proposal must establish separately

- Pin the platform, bridge/card revisions, firmware/settings, collector hashes,
  and isolated profile. Re-verify the wired control path, the PCI baseline and
  absence of the integrated core. Keep formal runs in the reviewed coordinator.
- Independently establish the last authorized device write and its sequence,
  engine idle and child isolation. A matching token is meaningful only if the
  test independently proves it represents the final relevant transfer, not
  an earlier descriptor or a CPU write. Reject aborts, stale samples and wrong
  endpoint identity. Never force a broken-forwarding state on the working unit.
- A CPU snapshot is **after** the endpoint response. A write could arrive
  between those points and look timely. A physical proposal must bound that
  gap with independently correlated evidence, or report only “visible by
  CPU sample,” not “ordered at read completion.” Visibility is not the same
  as physical DRAM persistence. The offline checkpoint is idealized.
- Keep buffers reserved until a separately approved teardown contract says
  they are safe to release. Timeout or ambiguous state retains ownership and
  the interlock. No automatic retry, release, or alternate success path.
- Require a reviewed isolated run plan and a credible negative control before
  hardware work. The model checks the classifier, not the hardware, capture
  timing, or late-write injection feasibility. There is no established
  physical negative-control setup; one passing run would not qualify DMA.

This change has no runtime, coordinator, PXE, DOS probe, or driver changes.
