# DynaBook SS 2000M: standalone CardBus and ATH5K delivery status

## Standalone CardBus diagnostic milestone complete

[C4.12 hardware run 47171808698](https://github.com/kevsthabest/ferric-drivers/issues/13#issuecomment-7387999206)
proved slot-zero CardBus bring-up for the DWL-G630 Rev C2 without
FERRIC.JLM: the three modules loaded, both Atheros register mappings
returned SREV 0x78, and stop, unload, and restoration were verified.
The [original source artifact](https://github.com/kevsthabest/ferric-drivers/actions/runs/47168573173/artifacts/15758745084)
was compared offline against the controller's order: the archive's size
and SHA-256 and all nine staged member hashes match. This is the
historical diagnostic build, not the latest branch head. Its original
order was one-shot; the artifact is not approval to run it again.

[PR #53](https://github.com/kevsthabest/ferric-drivers/pull/53) landed as `f2cb4f4` after the
[hosted driver build and DOS smoke tests passed](https://github.com/kevsthabest/ferric-drivers/actions/runs/48193839224). It makes
ATHCONN explain the existing DMA hold before accepting credentials; it
does not extend the hardware result or enable Wi-Fi.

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

## Shutdown review: decision for this release

**Keep standalone Wi-Fi on hold.** The reviewed sources document how to
stop the Atheros engines and how to isolate or reset the socket. I did
not find a documented guarantee that those actions also finish writes
already accepted upstream by the exact ToPIC100 / ALi M1644 path.

- The [Atheros AR5212 family reference, §§5.1 and 9.2.1](https://fccid.io/m/d66d309b5b4c3851cae8f49f3ce27ca661c40fb3162c97897a26f370b795621c.pdf#page=93)
  describes queue and FIFO controls. In [Linux ath5k](https://github.com/torvalds/linux/blob/v6.12/drivers/net/wireless/ath/ath5k/dma.c#L817-L860),
  the DMA stop reports an error if RX or a TX queue cannot stop.
  The [FreeBSD Atheros HAL](https://github.com/freebsd/freebsd-src/blob/releng/14.2/sys/dev/ath/ath_hal/ar5212/ar5212_recv.c#L56-L77)
  likewise treats RX-enable remaining set as a stop failure. These are
  endpoint checks, not proof of bridge or host completion on this model.
- Ferric's [CardBus `child_idle` predicate](../crates/ferric-cb-provider/src/platform.rs#L168-L182)
  checks PCI configuration (including child Bus Master Enable), not the
  Atheros engine or any posted-write queue. The [provider's stop path](../crates/ferric-cardbus/src/provider.rs#L100-L122)
  refuses an attached consumer, then restores the bridge/socket. This is
  appropriate for the memory-only diagnostic; it cannot certify buffer
  release after networking.
- The repository's [Toshiba ToPIC97 register reference](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/datasheets/toshiba-topic97-register-spec.doc)
  describes a write-buffer enable control, not a verified empty
  indication for this ToPIC100. The [M1644 product brief](https://device.report/m/eadba6cfbe469d681b85fd273015f84c45decef951489175e30bb471b4f61e2b.pdf#page=1)
  names programmable posted-write flushing without specifying the active
  policy or a completion guarantee. Turning the slot off or resetting
  the card cuts off new traffic; neither source establishes that this
  drains writes already accepted by the bridge or host.
- The [existing endpoint-read analysis](cardbus-dma-read-witness.md)
  identifies a possible ordering mechanism based on conventional PCI
  rules. It remains conditional on a fresh ordered read and the active
  platform's behavior through coherent host-memory visibility. A read
  of the right device ID alone is not sufficient.

Do not build or dispatch the promised networking smoke test on this
evidence. Reopen only with a documented completion mechanism applicable
to this exact path, or separately reviewed direct evidence that covers
both prior writes and host visibility. Lack of that evidence does not
undo the CardBus diagnostic pass. Preserve the working Wi-Fi boot and
keep the clock and broad qualification work parked.

## Saved evidence replay: what is already settled

The original hardware result is recorded in the [Gate D capture report](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427391617).
I independently replayed the original evidence ZIP (run 47448174269,
artifact 15900587352), matched its archive SHA-256 to the GitHub
artifact record, decoded the saved GD01 with the original reviewed
tools, and checked the active PCI snapshots. The original run predates
the later adapter's target-side hash comparison; archive integrity does
not retroactively add that check.

- Both saved SREV-page mappings resolve to **effective UC**
  (PAT index 2 selects UC−, with an MTRR of UC). That resolves the cache
  question for the recorded DMA-off capture. Do not rerun the cache
  collector or infer the state of a later boot from it.
- The active snapshot identifies ToPIC100 `1179:0617` rev `32` and
  M1644 `10B9:1644` rev `01`. Slot zero's diagnostic reports
  `wben=0`; the bridge command is `0006`, the Atheros child command
  is `0002`. These are control/readback values, not observations
  of pending writes. The child never mastered during the diagnostic.
  CardBus pre/post bytes match, and the original receipt records
  `cleanup_verified: true`.
- The [PCI bridge specification §5.5](https://0x04.net/~mwk/doc/pci/PCI-to-PCI%20Bridge%20Architecture%20Specification.pdf#page=78)
  gives a concrete rule for a compliant bridge: a read completion must not
  overtake earlier posted writes from the side being read. Its delayed
  transaction rules distinguish a delayed **read** completion from a
  delayed **write** completion; support for delayed transactions is not
  itself a counterexample. This supports the endpoint-read candidate.
  The saved snapshots do not establish ToPIC100/M1644 behavior through
  CPU-visible memory under actual DMA. The documented ToPIC97 buffer bit
  and M1644 product brief do not fill that exact gap.

**Disposition:** no repeat mapping run, timer work, or standalone
networking build on this evidence. The remaining finding must cover
completion of actual device writes through the two bridges, not just
reconfirm that the BAR is uncached or readable.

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
