# Gravis UltraSound Classic model for VSBHDA

This is a host-tested GF1 detection prototype. It is not linked into VSBHDA
and does not make a GUS available to DOS applications yet. It changes neither
the existing VSBHDA executable nor the DynaBook boot profiles.

The model exposes reset readback, selector/data byte lanes, word writes and
reads through +104h, and direct byte access to a caller-owned 1 MiB RAM window.
The RAM port does not advance the address, reset does not erase sample contents,
and the model represents a fully populated Classic card with a 20-bit RAM address.
Unmodeled register reads return all ones; unclaimed offsets or access sizes are
reported separately for the future adapter. The register-only core does not itself implement playback, DMA,
IRQ, timer or UART behavior. It uses the register descriptions in the
[Gravis UltraSound SDK](https://www.infania.net/misc1/GUS/docs/UltraSound%20Lowlevel%20ToolKit%20v2.22%20%2821%20December%201994%29.pdf)
and uses [DOSBox-X](https://github.com/joncampbell123/dosbox-x/blob/master/src/hardware/gus.cpp)
as a behavioral reference for the reset-release sequence and register latches.

Run the host probe from the repository root:

```sh
cc -std=c99 -Wall -Wextra -Werror -pedantic -fsanitize=address,undefined \
  drivers/vsbhda/gf1/gf1.c drivers/vsbhda/gf1/test_gf1.c -o /tmp/test-gf1
ASAN_OPTIONS=detect_leaks=0 /tmp/test-gf1
```

## Next: opt-in DOS probe

- Allocate and pin the model's RAM before installing any traps. Guard the
  adapter behind an opt-in flag. Use 240h as a candidate base, reject any
  overlap with the active SB/OPL/MPU traps, and register the exact owned ports
  in both real-mode and protected-mode paths. Check how each API delivers
  word I/O; support both an atomic word and a low/high byte pair. Unwind any
  partial registration; do not expose RAM to a live callback after freeing it.
- Boot FreeDOS without a QEMU GUS. Run the same reset/DRAM transaction from
  both execution modes. Require failure/absence with GUS disabled, success
  when opted in, and unchanged SB/MPU probes. Do not advertise a usable card
  to games until sample playback and interrupt handling land.
- Implement virtual DMA upload/completion and one voice through the existing
  PCM output before adding timers, loops, and game tests. Keep physical IRQ 11
  ownership and Voice 0 unchanged. Treat ALi voice offload as a later
  measured optimization.

## Sample engine rehearsal

The additive host test covers a bounded virtual DMA source callback to the
GF1 sample RAM, including backpressure, transfer-completion acknowledgement,
maximum pump size, and rejecting an out-of-range destination. The caller
must still supply the DOS guest DMA controller and forward completion as a
virtual GF1 interrupt. The test then renders the uploaded 8-bit sample with
one mono voice into signed stereo PCM, including pitch step, pan, saturation,
stop and looping. It compares the PCM values exactly. The sample engine itself does not install a VSBHDA mixer callback, and
nothing is audible in DOS from this draft.

## Guest-register rehearsal

The foreground fixture drives GF1 port writes rather than calling upload or
voice-start directly: 41h/42h select an 8-bit host-to-DRAM transfer and
acknowledge terminal count, while voice zero uses 00h–05h, 09h and 0Ah–0Ch
for control, frequency, start/end/current addresses, volume and pan. This
slice accepts only signed 8-bit samples, whole-sample addresses, forward
playback at the GF1-native render cadence, current=start, and full volume.
The end is exclusive in this slice. Other channel/format/volume cases are
not implemented. A test callback supplies the virtual DMA bytes; DOS 8237
state, IRQ dispatch, physical audio and the VSBHDA mixer are not connected.

## Isolated 8237 channel-3 and IRQ7 replay

This fixture API models byte programming of DMA channel 3, including the
shared byte flip-flop, page register, single incrementing memory-to-device
transfer, count (N−1), mask and terminal count. Only the isolated fixture may
own shared ports 0Ah–0Ch; production must bind to VSBHDA’s existing VDMA
instead of adding a second 8237 owner. Sample bytes come through a bounded
guest-memory callback. The model reports a virtual IRQ7 once per terminal
count, respecting mask, guest IF, refresh, and EOI; it does not deliver a
hardware or DPMI vector. The host replay checks exact PCM after programming
these guest registers and does not exercise a DOS client or the mixer yet.
