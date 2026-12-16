# MPU-401 Intelligent Mode protocol prototype

This is a host-tested core, not a DOS driver or a claim of game compatibility.
It does not change VSBHDA's existing UART path, touch an I/O port, or install
an IRQ/PIT hook. A caller serializes entries and supplies a clock and MIDI sink.
The guest bus model adds handlers for the command/data pair (normally
330h/331h) and a simulated IRQ9 (AT vector 71h). Polling still works: draining
the response FIFO withdraws an undelivered request. Once delivered, the
virtual IRQ stays in service until its slave and cascade EOIs both arrive.
Status reads never consume data. Guest masking and interruptibility defer
delivery, and UART mode uses polling without MPU IRQs.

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

The IRQ9 adapter is not connected to DOS yet. For the opt-in VSBHDA
integration, keep a single owner for the MPU port pair and pass both the
real-mode QPI and protected-mode trap paths through the adapter. Use an
independent time source, not the ALi shared IRQ11 or audio buffer cadence as
the MPU clock. Keep the existing guest SB interrupt path intact: the pinned
VSBHDA dispatcher uses the SB vector and does not handle virtual slave EOIs.
Deliver IRQ9 through a separate guest-vector path, and route only EOIs
belonging to its virtual transaction to the adapter. Preserve real PIC
traffic and SB IRQ behavior. Test masked/polled reads, vector 71h delivery,
slave/master EOIs, and SB playback running alongside it before enabling it
on hardware. Reset-busy timing and conductor commands are also pending. The DynaBook target is an opt-in path beside
unchanged UART mode. Do not load SoftMPU on the same ports at the same time.

Intelligent Mode is a way for games to talk to the MIDI interface. It does not
turn a SoundFont into an MT-32 LA synthesizer; custom Roland SysEx patches
need a compatible synth backend. Test a representative early Roland game and
repeat the existing DOOM UART/SB16 test before any default boot changes.

## Disposable VSBHDA trap rehearsal

`MPUIRQ.EXE` is a CI-only foreground build, never included in the native
game audio kit. Its normal install path is disabled. In separate scratch
FreeDOS boots with Jemm/QPIEMU and the pinned
HDPMI 3.24, the runner:

1. Issues protected-mode IN/OUT instructions to 330h/331h through HDPMI
   and checks that the VSBHDA trap callback received them.
2. Runs a V86 client that arms a timed MIDI track via QPIEMU. After that
   client returns, the fixture observes one BIOS timer tick (no MPU poll),
   advances the model, checks the emitted MIDI bytes and services the virtual
   IRQ9 through DPMI's simulated real-mode INT 71h. Only the V86 handler reads
   the resulting track request. The fixture restores the vector and traps.

This proves the two actual port transport paths and a foreground real-mode
vector call if the rehearsal passes. It does **not** claim asynchronous
delivery to another running game, a resident clock, protected-mode vector
delivery, live PIC EOI interception, or simultaneous SB16 audio. There
are no physical PIC configuration writes and no audio backend is selected.

The separate `/FMPUASYNC` run chains the BIOS INT 1Ch timer hook while
a V86 workload is still running. The workload never polls the MPU. The
first tick must not dispatch; the second must deliver exactly one INT 71h
request, with the IRQ handler witnessing the foreground workload active.
A test-only QPI gateway at 332h advances the model and closes virtual
service; there is no physical EOI or PIT reprogramming. The test restores
both vectors and uninstalls the traps. This is asynchronous V86 delivery
inside a disposable guest run, **not** a resident timer, full-resolution
sequencing, protected-mode game IRQ injection, or concurrent SB playback.

A fourth disposable boot invokes `MPUIRQ /FMPURESID` and returns to
COMMAND.COM through the existing VSBHDA TSR exit. The separate
`MPUGUEST.COM` process installs its own real-mode IRQ9 vector, programs
the MPU ports, and waits for the interrupt without polling them. The
fixture requires the same two-tick/one-dispatch/one-EOI receipt and expected
MIDI bytes. The guest restores IRQ9 before exit; discard the VM to reclaim
the fixture's other resident resources. This probe still selects no
sound card and is not a staging artifact or a proof of SB16 coexistence.

The `/FMPUSB` CI-only lane registers the MPU test ports with the *same*
VSBHDA trap owner as the emulated SB16. A separate FreeDOS program starts
an SB16 8-bit digital DMA transfer, samples its changing count inside the
MPU IRQ9 handler, then requires SB completion IRQ5. It also checks the
expected tone in the emulator's Intel AC97 WAV output with its matching ICH.DRV, with no ISA SB16
device configured. This is a QEMU coexistence check; it does not qualify
physical ALi, arbitrary DOS titles, or the fixture's staging for daily use.
