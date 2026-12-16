# Space Quest III original DOS demo: candidate, not qualified

The [Sierra archive index](https://www.wiki.sierrahelp.com/index.php/Space_Quest_III_Demo)
identifies the original noninteractive DOS demo as v1.0A, SCI 0.000.453
(March 23, 1989). Its original ZIP link returned “File not found.”
[ScummVM's demos index](https://www.scummvm.org/demos/) lists a public copy,
but the linked ZIP could not be fetched from this review environment.
Neither its complete contents nor redistribution terms were verified.
Do not commit, package, or copy the archive into an Actions artifact.

The [SoftMPU compatibility list](https://github.com/bjt42/softmpu/wiki/Compatible-Intelligent-Mode-Games)
marks Space Quest III as intelligent-mode compatible, not as an MPU-IRQ
title. That is full-game compatibility evidence, not proof for the demo's
driver revision. This candidate must not be used to certify IRQ9, exact
PIC EOI behavior, or arbitrary real-mode games.

## When a lawful original copy is available

1. In temporary storage list the files and record the archive hash and
   exact interpreter/music-driver identity. Require Sierra's original
   executable, matching game data, and an original Roland MT-32 driver or
   documented configuration for the demo. A ScummVM data-only archive or
   third-party installer is not a valid original-driver test. Do not run
   it on the host.
2. Boot the unchanged DOS program in a disposable emulator with a known
   working intelligent-mode MPU-401 at 330h and compatible MT-32 output.
   Select the game's original Roland option. Capture the reference MPU
   command/reply sequence, note/SysEx event timing, and any PIC accesses
   until completion or looping. Do not collect copyrighted audio for
   redistribution. If UART-only or no driver starts, stop: this demo is
   not evidence for intelligent-mode playback.
3. Repeat with separate stock/off and candidate-on FreeDOS boots. Keep
   the original interpreter/data unmodified, no fixture port in the app,
   and use the same sound mode. Count unsupported commands and queues,
   verify the opening music starts and advances without stuck notes or
   hang, record event timing against reference, and verify cleanup via a
   subsequent DOS audio probe. An audible generic SoundFont is not
   evidence that custom Roland SysEx timbres are correct.

Before broad compatibility claims, traces must establish reset/busy timing,
command coverage (including any conductor usage), whole-event backpressure,
temporal accuracy beyond the current BIOS tick fixture, and applicable MT-32
SysEx handling. An IRQ-driven client remains a separate test for masked
delivery, PIC/EOI semantics, and concurrent SB16 activity.
