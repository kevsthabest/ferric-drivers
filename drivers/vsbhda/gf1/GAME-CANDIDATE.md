# GUS game candidate gates

The disposable AC97 fixture separately proves interrupt routing and audio:
standard resident VSBHDA delivers SB IRQ5, and the GUS path dispatches a distinct
V86 INT 0Fh only after the GF1 DMA terminal condition. Normal GF1 and 8237
programming now arms a bounded read-only three-byte client submission; an
unsupported auto-init attempt is refused. No private app command starts the
transfer. The remaining private 33Eh gateway connects the BIOS-timer fixture
and virtual EOI; it is not a GUS hardware interface. The virtual GUS EOI never
writes physical PIC state.
Protected-mode client IRQ7, broader GF1 compatibility, real silicon, and
game compatibility are not claimed.

Smallest changes before staging a first GUS game:

1. Generalize the initial three-byte source admission to bounded,
   ownership-checked guest DMA3 translation using the sole shared VDMA owner. Check memory against admitted
   guest ranges, preserve controller-wide flip-flop semantics, and reject
   unimplemented 8237 modes rather than silently passing them through.
2. Integrate separate IRQ7 admission and EOI into the existing VPIC trap
   owner without changing global SB routing or the physical IRQ mask. Dispatch
   only an admitted client vector, honor guest masking/priority and in-service
   state, and prove separate real/protected clients before claiming both.
   Refuse conflicts if SB or the physical backend uses IRQ7 or DMA3 is owned.
3. Teach the bounded GF1 model enough registers, sample formats, and voice
   behavior for one explicit DOS title/profile. Run that unmodified title
   first in FreeDOS/QEMU alongside a feature-off SB16 control. Do not infer
   production or game compatibility from synthetic audio alone.

All current builds are fixtures. Keep native DynaBook, Option 6, and default
shipping profiles unchanged until the above are proven and separately approved.
