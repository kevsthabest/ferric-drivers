# Gate D: host visibility observation (offline proposal)

**Status: model only. Not a hardware runbook. Keep `DRAIN_QUALIFIED=false`.**
The [live cache capture](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427391617)
established effective UC for the measured mappings, not bridge ordering.
[The offline bridge review](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427611983)
did not establish a completion guarantee from ToPIC100 through M1644.
The clear POSTEN bit is a configuration observation, not enough to rule out
buffering anywhere on the path.

## What the model checks

`python3 scripts/model_gate_d_visibility.py -v` evaluates all 12 valid schedules of two synthetic writes, an endpoint-read
completion and a later CPU sample. Each trial must start from a known prior
value. Unexpected words, regressions and inconsistent ordering are invalid,
not just slow. The modeled results are:

- **OBSERVED:** An independent observation at read completion already saw
  both words, and the later samples corroborate that observation.
- **INDETERMINATE:** Both words are visible by the CPU sample, but either
  completion evidence is missing or one/both words arrived during the gap.
- **INCOMPLETE:** One or both words were still missing at the CPU sample.
  Eventual arrival cannot change this outcome.
- **INVALID:** Bad identity, unknown prior, unexpected content, or evidence
  that contradicts the modeled order.

The independent observation is a synthetic input, not something a normal DOS
CPU sample provides. No result qualifies DMA.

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
  as physical DRAM persistence. The modeled completion snapshot represents independent truth and is not a substitute for physical instrumentation.
- Keep buffers reserved until a separately approved teardown contract says
  they are safe to release. Timeout or ambiguous state retains ownership and
  the interlock. No automatic retry, release, or alternate success path.
- Require a reviewed isolated run plan and a credible negative control before
  hardware work. The model checks the classifier, not the hardware, capture
  timing, or late-write injection feasibility. There is no established
  physical negative-control setup; one passing run would not qualify DMA.

This change has no runtime, coordinator, PXE, DOS probe, or driver changes.
