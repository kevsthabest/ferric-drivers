# Standalone M5451 audio prerequisites

VSBHDA's ALI5451 backend already owns its DMA ring, hardware voice and
interrupt handler. Detection still calls FERRIC.JLM via the V86 FD01 entry:

* AX=002Bh initializes the M5451/AC'97 codec and amplifier and sets the
  M1533 PIRQ route/legacy PIC for IRQ 11. It does not allocate VSBHDA's DMA.
* AX=0022h fills a 40-byte AudioInfo record; the adapter consumes presence,
  PCI revision, IRQ and I/O port base.

This package supplies only a standalone candidate's **read-only IRQ
route planner**. It checks a supplied F-segment image against a checked,
unique PCI IRQ table, verified router coordinates, the exact audio PCI
slot/pin and the permitted IRQ mask. No-register fallback is intentional.
The indexed route layout is cross-checked against [Linux pirq_ali_set](https://github.com/torvalds/linux/blob/master/arch/x86/pci/irq.c).
No integrated behavior or VSBHDA binary changes; this does not initialize
the codec, route IRQs, allocate DMA, or prove this firmware has a usable
table. A future adapter must prove same-boot identities/ownership and
mixer/controller state before publishing any standalone preparation result.

To run host tests from the repository root without applying Cargo's custom
bare-metal target:

```sh
rustc --edition=2024 --test crates/ferric-audio-core/src/lib.rs -o /tmp/ferric-audio-route-tests
/tmp/ferric-audio-route-tests
```

## Offline codec script

The optional `offline-codec` feature models the existing revision-01
M1533/M5451 reset and primary AC'97 power/ID/mixer sequence behind a
caller-supplied transport. Its script refuses a changed device, invalid
BAR, bus master on, reset readback mismatch, stalled sample timer,
codec-busy timeout or unproven codec. It issues no speculative busy clear
or IRQ/PIC/DMA/voice operations. A failure after mutation is not proof of
rollback. A future hardware caller must separately claim the reset domain
and establish D0, interrupt masking, I/O resources, and recovery rules.

Neither ALIAUD.JLM nor the integrated build enables this feature. The
existing integrated source, dependencies, and live reset/mixer behavior
are unchanged.

    rustc --edition=2024 --test --cfg 'feature="offline-codec"' crates/ferric-audio-core/src/lib.rs -o /tmp/ferric-audio-codec-tests
    /tmp/ferric-audio-codec-tests
