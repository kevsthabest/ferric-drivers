# Standalone AR2413: quarantined functional test plan

**Design for review, not an executable order. No adapter, artifact, or hardware
run is approved by this document.** The goal is to see whether the standalone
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
   before allowing device bus mastering. DOS process termination or transport
   loss must not free any of it. No software buffer check supplies an IOMMU or
   protects arbitrary memory from a malfunctioning device.
3. The test build must not expose normal detach/unload/restart or an unlock
   path after any attempt to enable mastering. Every stop path, including a
   timeout, can report a verdict but retains the region, linked mappings and
   resource claims. Where hardware still responds, stop submissions, verify
   engine idle and read back child bus-master disabled; that isn't proof of
   completion and doesn't release ownership. Test the retention behavior on
   success, late/failed stop, malformed read, and lost control connection.
4. Use a disposable standalone boot with a verified wired control session and
   an operator at the console, no resident Ferric core or other test running,
   and working volumes protected from test writes. Validate the reboot/recovery
   baseline and how evidence survives a hardlock; no automatic reboot, profile
   edit, forced unload, or interlock reset. Confirm that the data path can be
   exercised without installing a second stack on the control packet-driver
   interrupt. A distinct test peer/harness must supply route evidence.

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
succeeded. After evidence collection, the owner performs the separately
reviewed cold recovery; the coordinator verifies a fresh boot and baseline
before another hardware action. If containment, control, or recovery cannot
be demonstrated first, do not dispatch.
