# GUS game candidate gates

The disposable AC97 fixture separately proves interrupt routing and audio:
standard resident VSBHDA delivers SB IRQ5, and the GUS path dispatches a distinct
V86 INT 0Fh only after the GF1 DMA terminal condition. Normal GF1 and 8237
programming now arms a bounded read-only three-byte client submission; an
unsupported auto-init attempt is refused. No private app command starts the
transfer or acknowledges the interrupt. Ordinary master-PIC specific EOI
(OUT 20h,67h) is consumed by the stock VPIC port handler extension while GUS
IRQ7 is in service. This does not claim safe nonspecific GUS EOI. The
remaining private 33Eh gateway is used only by the BIOS-timer fixture; the
virtual GUS EOI never writes physical PIC state.
Protected-mode client IRQ7, broader GF1 compatibility, real silicon, and
game compatibility are not claimed.

Smallest changes before staging a first GUS game:

1. Generalize the initial three-byte source admission to bounded,
   ownership-checked guest DMA3 translation using the sole shared VDMA owner. Check memory against admitted
   guest ranges, preserve controller-wide flip-flop semantics, and reject
   unimplemented 8237 modes rather than silently passing them through.
2. Extend separate IRQ7 admission and EOI in the existing VPIC trap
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

## First upstream unmodified app

Build the DOSkutsu project's [GUSTONE.EXE tone probe](https://github.com/ecliptik/doskutsu/blob/fd83a642b269bc105ef3814d40715d62dcf2f460/.sdl-dos-ports/shared/tests/probes/gustone.c)
at upstream commit `fd83a642b269bc105ef3814d40715d62dcf2f460` without changing its
source; the repository's `gustone` make target builds it. It is a smaller gate than
a full game: no patch bank, audio files, or synthetic Ferric-specific commands.
Run it first against a known GUS emulation control, then against the fixture,
and require its timing/PCM tone rather than merely a successful probe exit.
This is a candidate from source inspection, not an off-machine run yet.

Source-visible gaps for that probe's normal GUS path:

- At base 240h it programs `240h` mix/latch selection and `24Bh` IRQ/DMA
  routing latches and starts with GF1 reset 0→1. The fixture currently traps
  only the 34xh GF1 window; do not let those setup writes hit physical I/O.
- It PIO-loads samples via `347h` and DRAM address registers 43h/44h (already
  modeled), then plays a loop with active-voice count register 0Eh. Current
  render step has no rate change from active-voice count.
- It stops and initializes multiple voices, writes volume-ramp registers
  06h/07h/08h/0Dh and arbitrary volume 09h, and issues documented double
  writes to voice control 00h. The fixture supports only voice 0, a fixed
  full-volume case, and does not model the ramp/voice-rate behavior.
- It is a DJGPP DOS client: require the ordinary protected-mode port-trap
  route, independent of the current V86 IRQ7 proof. The PIO tone probe may be
  reached before general DMA and protected-mode IRQ7 qualification.

Then try the publicly distributed [DOSkutsu game and SETUP](https://github.com/ecliptik/doskutsu/releases)
Gravis sound-effects test with its game assets. The full game's GUS music
also needs user-supplied Gravis `.PAT` instruments, which are not necessary
for the first upstream tone gate.

## Direct-volume and rate reference for this gate

The bounded direct-gain conversion follows the GF1 exponent/mantissa law
in [QEMU's pinned GF1 mixer](https://github.com/qemu/qemu/blob/ae35f033b874c627d81d51070187fbf55f0bf1a7/hw/audio/gusemu_mixer.c),
normalized to unity at register value FFFh. Larger voice-count settings adjust
the single modeled voice's playback cadence relative to the 48 kHz sink;
this is not implementation of additional voices or of volume ramps.

The default upstream ramp now has its own reference/candidate lanes. The model
implements only the bounded single-voice one-shot volume envelope; loop/ramp
IRQ and additional voices still need qualification. Direct volume remains a
separate regression rather than standing in for the upstream default.
