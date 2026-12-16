# MPU-401 Intelligent Mode protocol prototype

This is a host-tested core, not a DOS driver or a claim of game compatibility.
It does not change VSBHDA's existing UART path, touch an I/O port, or install
an IRQ/PIT hook. A caller serializes entries and supplies a clock and MIDI sink.

Implemented slice: reset and reply/status FIFO, UART transition, version and
revision queries, tempo/timebase settings, track-mask setup, and start/stop
of up to eight timed tracks. Tracks request one event at a time, support
channel-message running status, and retire on an end marker. A sink must
accept whole events or report backpressure; a due event is kept for retry.
The caller can advance elapsed microseconds in slices up to 100 ms using
an independent monotonic clock; the accumulator preserves fractional ticks
across slices and tempo changes. Direct channel messages (D0–D7), selected
system-common messages, and complete SysEx packets up to 256 bytes (DF)
also reach the sink. Oversized SysEx is refused without emitting a partial
packet. Reset is immediate in this prototype and replies are polling-only.
Command/data behavior is checked against the
[SoftMPU reference](https://github.com/bjt42/softmpu/blob/master/SRC/MPU401.C).
The [Roland setup guide](https://cdn.roland.com/assets/media/pdf/MPU401_Setup.pdf)
documents the common MPU port and IRQ convention.

The CI artifact `mpu401-freedos-replay` contains `MPUREPLY.EXE`, a
non-resident, self-contained DOS test of these transcripts with a synthetic
clock and capture sink. It does not probe or control an MPU port, require a
game, emit audio, or test IRQ delivery. Running it at a DOS prompt should
print `MPU401: handshake, routing, timing and FIFO tests PASS`.

Next, add reset-busy timing and conductor commands. Add virtual IRQ routing and
acknowledgment only after the real-mode and protected-mode trap paths can pass
the same transcripts. Do not use the ALi shared hardware IRQ as the guest MPU
IRQ, and do not use a buffer refill as a substitute for the MPU clock without
measuring the resulting timing. The DynaBook target is an opt-in path beside
unchanged UART mode. Do not load SoftMPU on the same ports at the same time.

Intelligent Mode is a way for games to talk to the MIDI interface. It does not
turn a SoundFont into an MT-32 LA synthesizer; custom Roland SysEx patches
need a compatible synth backend. Test a representative early Roland game and
repeat the existing DOOM UART/SB16 test before any default boot changes.
