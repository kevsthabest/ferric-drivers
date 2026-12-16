# MPU-401 Intelligent Mode protocol prototype

This is a host-tested core, not a DOS driver or a claim of game compatibility.
It does not change VSBHDA's existing UART path, touch an I/O port, or install
an IRQ/PIT hook. A caller serializes entries and supplies a clock and MIDI sink.

Implemented slice: reset and reply/status FIFO, UART transition, version and
revision queries, tempo/timebase settings, track-mask setup, and start/stop
of up to eight timed tracks. Tracks request one event at a time, support
channel-message running status, and retire on an end marker. A sink must
accept whole events or report backpressure; a due event is kept for retry.
Reset is immediate in this prototype and replies are polling-only.
Command/data behavior is checked against the
[SoftMPU reference](https://github.com/bjt42/softmpu/blob/master/SRC/MPU401.C).
The [Roland setup guide](https://cdn.roland.com/assets/media/pdf/MPU401_Setup.pdf)
documents the common MPU port and IRQ convention.

Next, add a test clock with tempo/timebase conversion, reset-busy timing,
conductor commands, direct MIDI and SysEx. Add virtual IRQ routing and
acknowledgment only after the real-mode and protected-mode trap paths can pass
the same transcripts. Do not use the ALi shared hardware IRQ as the guest MPU
IRQ, and do not use a buffer refill as a substitute for the MPU clock without
measuring the resulting timing. The DynaBook target is an opt-in path beside
unchanged UART mode. Do not load SoftMPU on the same ports at the same time.

Intelligent Mode is a way for games to talk to the MIDI interface. It does not
turn a SoundFont into an MT-32 LA synthesizer; custom Roland SysEx patches
need a compatible synth backend. Test a representative early Roland game and
repeat the existing DOOM UART/SB16 test before any default boot changes.
