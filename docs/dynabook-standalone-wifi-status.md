# DynaBook SS 2000M: standalone CardBus and ATH5K delivery status

## Ready as diagnostics

[C4.12 hardware run 47171808698](https://github.com/kevsthabest/ferric-drivers/issues/13#issuecomment-7387999206)
proved slot-zero CardBus bring-up for the DWL-G630 Rev C2 without
FERRIC.JLM: the three modules loaded, both Atheros register mappings
returned SREV 0x78, and stop, unload, and restoration were verified.
The [original source artifact](https://github.com/kevsthabest/ferric-drivers/actions/runs/47168573173/artifacts/15758745084)
was compared offline against the controller's order: the archive's size
and SHA-256 and all nine staged member hashes match. This is the
historical diagnostic build, not the latest branch head. Its original
order was one-shot; the artifact is not approval to run it again.

## Why standalone Wi-Fi cannot connect yet

- Both [standalone scan and connect](https://github.com/kevsthabest/ferric-drivers/blob/69e7777d4986974f006af6763ee663574fb1d87e/crates/ferric-ath-provider/src/lib.rs#L110-L160)
  call `ath_dma_start` before radio frame exchange. The standalone tree
  already includes the [association/transport session](https://github.com/kevsthabest/ferric-drivers/blob/69e7777d4986974f006af6763ee663574fb1d87e/crates/ferric-ath-provider/src/session.rs)
  and [DOS packet API](https://github.com/kevsthabest/ferric-drivers/blob/69e7777d4986974f006af6763ee663574fb1d87e/crates/ferric-ath-provider/asm/ath_jlm.asm#L413-L469);
  the packet driver will not install before a link exists. There is no
  demonstrated PIO fallback for this code.
- The [DMA lease](https://github.com/kevsthabest/ferric-drivers/blob/69e7777d4986974f006af6763ee663574fb1d87e/crates/ferric-ath5k/src/dma_lease.rs#L25-L65)
  checks isolation before locking memory. The [ATH5K platform adapter](https://github.com/kevsthabest/ferric-drivers/blob/69e7777d4986974f006af6763ee663574fb1d87e/crates/ferric-ath-provider/src/dma_platform.rs#L1-L29)
  deliberately cannot report the required completion with its current
  policy. Independently, the [CardBus provider](https://github.com/kevsthabest/ferric-drivers/blob/69e7777d4986974f006af6763ee663574fb1d87e/crates/ferric-cb-provider/src/lib.rs#L87-L97)
  refuses any request to enable child mastering. Passing the CardBus
  diagnostics does not bypass either guard.
- The [working integrated image](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7421371012)
  did exchange real Wi-Fi traffic. Its [connection code](https://github.com/kevsthabest/ferric-dos/blob/af1a0a5c010a82ad76cf111b2816a7d138610ec7/crates/gate1-svc/src/ath5k.rs#L2082-L2154)
  locks a DMA buffer and uses hardware RX/TX descriptors. The result
  supports reuse of the radio and networking code, but does not
  establish standalone buffer ownership, stop, or unload.

## Keep the remaining work small

The open question is how the exact AR2413 and ToPIC bridge can stop
using host memory safely. Keep it local to the existing CardBus/ATH5K
ownership and teardown. The driver must retain the buffer and refuse
unload whenever completion is unproven. Do not copy the integrated
driver's lifetime assumptions, add a second networking stack, or treat
a timer calibration or a successful transfer as proof of completion.

The first standalone networking acceptance is one association, a small
checksummed send and receive, and a verified stop with resource
restoration, all without FERRIC.JLM. Until there is a supported path to
hold or safely release the buffers, do not dispatch, change the DMA
guards, or call the Wi-Fi module ready. Keep the existing working
integrated boot unchanged. No new hardware run was used for this review.
