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
