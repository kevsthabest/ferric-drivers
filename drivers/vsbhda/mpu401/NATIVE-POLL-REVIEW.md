# Native real-mode polling review manifest

**Decision: HOLD. No test executable or hardware staging order exists.**

This is the minimal proposed first review target: opt-in, real-mode-only
standard-port MPU polling, with the guarded Ferric native M5451 audio route.
Preserve existing standalone SB16, SoundFont, Option 1, and Option 6.
Do not include game IRQ9, protected-mode helper, RTC/PIT ownership, ICH fixture,
private fixture commands, predeclared score, or the folded test callback in a
DynaBook kit. A stock or ordinary DOS boot must be unchanged.

## Why even a clean bench package is not yet qualified

- [Native ALi backend](../ferric_native.c) uses a 4096-byte Voice 0 ring and a
  2048-byte half. At S16 stereo/48 kHz this is a 1024-frame lap (21.333 ms),
  whereas a BIOS tick is 54.925 ms. A modulo CSO and an observed accepted
  interrupt do not distinguish missed laps or coalesced flags. ICH's
  independently bounded 32-descriptor observation cannot certify this ring.
- `native_position` deliberately returns producer + one frame as a fallback
  on invalid/stopped/wrong-voice reads. That is a refill hint, never evidence
  that hardware progressed. `native_interrupt` reports a handled interrupt,
  not a count of elapsed half-ring events.
- [Pinned build patch](../patch_guarded_loader.py) applies
  `native_refill_limit` **inside** `AU_writedata`. It can clip a write to a
  smaller whole-frame count or skip it entirely, after the current synth
  renderer has mutated its timeline and voice state. The outside return is
  only success/zero, not a frame-commit receipt. Reusing the experimental
  ICH callback here can therefore play notes late or skip them while audio
  is stopped, ambiguous, or short. Do not weaken the native DMA safety gap.

## Minimum extraction and review gates

1. Separate the protocol core from fixture globals. Keep default UART and SB
   unchanged; a new explicit option owns only the standard MPU port pair in
   real mode and refuses incumbents, duplicate ownership, and unsupported
   modes/resources. Preserve status semantics on queue full; enqueue complete
   channel messages or backpressure without leaking a partial prefix.
2. Provide a backend-owned, separately audited native progress witness
   with explicit valid/started, confirmed Voice 0, stop/reset generation,
   and a no-lap bound short enough for this native ring. A stale position,
   startup fallback, stopped engine, equality, generation change or ambiguity
   refuses timeline advancement. If no trustworthy independent elapsed marker
   exists, hold the high-resolution route; it is not fixed by polling faster.
3. Reserve a verified whole-frame room window *before* mutating synth state
   and report actual committed frames. Emit/render only that reservation, or
   choose an explicitly rollback-safe model; no second producer may race.
   Preserve the existing DMA safety gap and no write while unowned/invalid.
   Test mocked short/zero commits, producer equality, false cursor, wrap/lap,
   stale/duplicate interrupts, pause/resume, reset and busy refusal. Keep
   protocol and synth all-or-nothing on stop or pending events.
4. In disposable FreeDOS, prove standard-port polling plus live refills
   without private application-side gates, clean reset/stop/exit and re-entry,
   no stuck notes, and stock UART/SB16 and observable audio controls.
   Separately confirm the real backend clock/lease contract; a host mock
   plus QEMU ICH tone does not attest native M5451 progress.
5. Only then publish a pinned, default-off, copy-only bench review kit with
   source-head seal, exact compatible HDPMI/Jemm/QPI and ALi module pins,
   checksums, staged path, refusal markers and cold-boot fallback cues.
   Packaging, boot-profile edits, physical validation and any game/synthetic
   compatibility claims require separate evidence.

For a future original DOS game lead see the separate SQ3 demo provenance
notes. An original demo pass would only characterize its actual polling and
timing behavior; it would not certify IRQ9 or general game compatibility.


## Source audit: why a count-only wrapper is insufficient

In pinned upstream [SNDISR.C](https://github.com/Baron-von-Riedesel/VSBHDA/blob/d14149613d26caa5680d65748c6b8ed0283a6d12/src/SNDISR.C#L294-L310),
the handler can enable interrupts before choosing buffer space. The [mix and
write sequence](https://github.com/Baron-von-Riedesel/VSBHDA/blob/d14149613d26caa5680d65748c6b8ed0283a6d12/src/SNDISR.C#L702-L714)
consumes MIDI messages and advances synth voices before the guarded write
knows the exact allowed length. Changing the return value would report loss
after those irreversible changes, not prevent them. The native hardware MIDI
patch also calls `ferric_native_midi_tick` immediately after accepting an
audio IRQ; MMIO programmed hardware voices cannot be rolled back by a PCM
transaction.

Pinned [TinySoundFont](https://github.com/Baron-von-Riedesel/VSBHDA/blob/d14149613d26caa5680d65748c6b8ed0283a6d12/src/tsf/TSF.H)
does not provide a checkpoint we can use in this interrupt. Its `tsf_copy`
allocates a new object and intentionally clears its voice array, voice count
and channel state, so copying it does not resume current playback. A
transactional software option must preallocate and bound a faithful
voice/channel/event-state checkpoint, render to private staging PCM, reverify
epoch/ownership/forward progress immediately before an exact copy, and only
then publish the committed synth state. Otherwise the backend must guarantee
an exclusive, exact writable window for the **entire** effectful render and
copy, including a trustworthy no-lap bound while a throttled CPU renders.
Neither guarantee exists in current source. Keep hardware MIDI scheduling
separate until its own safe timing/ownership contract is demonstrated.

The host-only `native_frame_contract.h` demonstrates terminal refusal when
the proposed exact-copy promise is violated; it is not a driver seam or a
state checkpoint. Leave the existing API and working boot route untouched.


### Ranked implementation choices

1. **Prefer a backend-owned exact render-and-commit reservation**, if a
   qualified ALi progress/generation witness and a provable upper bound on
   effectful rendering can protect the full window. This is the smaller
   resident-memory and real-time cost for the DynaBook; require proof under
   the supported throttled CPU budget, not a nominal period calculation.
2. **Otherwise prototype an allocation-free transactional software synth**:
   isolate the complete MIDI/parser/channel/voice state in preallocated
   staging, copy an exact revalidated PCM block, then publish the staged
   state. Benchmark memory and interrupt cost. Refuse if it cannot meet the
   hardware's copy/no-lap conditions or if it cannot faithfully replay
   active voices. This is not a solution for already-issued M5451 hardware
   MIDI writes, which require a separate qualified scheduling contract.

If neither scope can prove these prerequisites, keep native MPU bench
packaging on HOLD rather than stage a fallback that advances uncommitted time.

### Transactional software prerequisite (source only)

The pinned TinySoundFont adapter in `tsf_transaction.h` reserves all voice
and 16 channel state in the foreground, renders complete admitted channel
events to private PCM, and publishes progress only after an exact sink
receipt. Zero discards private state; an unexpected nonzero short receipt
latches HOLD. Tests compare byte-exact PCM against an independent real
TinySoundFont instance and verify both voice/controller rollback and no
allocations during rendering. The extra scratch instance includes the
pinned synth's lookup tables, so measured resident and interrupt costs
remain prerequisites before using it on the DynaBook.

The native callback's strict exact-room query refuses stopped/invalid
hardware or insufficient room without clipping or synthesizing a cursor.
It is not a work-duration, no-lap, or write-ownership guarantee.
Connecting the two would still require a separately qualified exact-copy
window, a serialized and bounded protocol/parser handoff, and an observed
native progress clock. Neither new helper is enabled in the shipping
driver. No executable is provided for staging.


### STOP evidence and read-only Option 2 capture

The [pinned Linux ALi driver](https://code.googlesource.com/linux/torvalds/linux/+/bfdc0edd11f9501b891a069b5bbd3b16731941e1/sound/pci/ali5451/ali5451.c#606) issues a
channel bit to STOP; the implementation does not furnish an acknowledgment
that all outstanding PCI reads or prefetched data retired. Ferric's
[existing quiet-retain path](../ali_voice0.c) deliberately keeps the DMA
ring pinned even after STOP, interrupt disable, and the applicable
PCI-command readback. No identified device-specific primary document
guarantees retirement from those readbacks or licenses immediate re-use.
Neither quiet readback nor disabling bus mastering is promoted to a fence.

This draft appends up to eight `ALIFENCE` tuples to the existing opt-in
`/FALITRACE` startup report, inside the same bounded sampling loop. Each tuple
gives raw STIMER before/after, observed CSO, CIR voice before/after, START
running bitmap before/after and a usable flag. Invalid, stopped,
wrong-voice or delayed brackets are rejected. It adds no register writes,
new standby/stop/restart command, cursor mutation, polling loop, or default
activation. Host tests only verify readout and refusal semantics.

After separate authorization, first confirm an attended cold Option 2
boot with no other audio driver. A separately reviewed data-only bench
order should capture the identical read-only receipt at full speed and
THROTTLE 5 with the existing native Voice 0 route, recording exact
bench package/source/HDPMI hashes, controller revision, actual rate,
ring geometry, and all tuples (including unusable points). Compare
successive valid intervals modulo STIMER and CSO, including a CSO wrap,
not merely total movement at startup. If there is no wrap in this short
capture, mark that gate inconclusive. Unusable points, missing tuples,
unstable selection/run state or unexplained deltas do not qualify timing.

This capture cannot qualify a stopped read, a different START generation,
a PCI drain, or a restart. Those require a separate owned stop/restart
diagnostic with pinned buffer retention and a primary retirement guarantee
or independent bus observation exposing outstanding read completion.
Do not free or write the stopped ring as a test; do not use ordinary
STOP, empty flags, unchanged CSO, delay-alone, or read-after-copy as a
proof of DMA exclusion. Keep native MPU and any combined staging on HOLD.


### Canonical software blocks with committed-prefix accounting

A software-only integration need not stop the chip between writes. The
host-tested alternative renders one 64-frame TinySoundFont effects block
exactly once in private, copies only the accepted prefix, and resumes at
the next unsubmitted frame without replaying the synth at different block
lengths. The live synth and frozen FIFO batch publish only when the block
is fully submitted. Submission count is distinct from synth publication
and from physical playback; a receipt does not establish when the DAC
played each sample. If the non-reusable device generation or event ticket
changes during a partial block, do not consume the MIDI events or reuse
the suffix. The next session would need an explicit fresh synth/parser
reset. This is an allocation-free transaction after foreground setup, not
an implementation of the actual writer or IRQ9.

For native integration, retain the current whole-frame refill guard,
producer and stock SB path. Add a separate opt-in count-returning copy
entry at the one existing native ring producer, after the guard clamps
the request and before publishing the producer (never substitute the
legacy boolean return); report only synchronous bytes copied. Do not let
a second producer write from a callback or re-enable interrupts during
ownership transfer. The actual ring owner must supply a real lifetime
generation and single-producer serialization, including stop, detach and
failed start. The protocol owner must pin a complete-event FIFO ticket
independently. Prove one-output-lane mixing so a retained MIDI suffix is
neither skipped nor copied over a second SB output; do not advance an SB
DMA cursor speculatively. The host sink only supplies those witnesses
synthetically. Retaining existing refill safety does not prove PCI
drain, wall-clock/per-game MPU timing, arbitrary IRQ9, or M5451
acceptance on the actual DynaBook. No runtime entry is enabled.


### Count-returning ALi component (not enabled)

`ferric_native_copy_prefix` is the separately audited driver-side receipt
component. It preserves the existing native refill guard, rejects an
invalid physical CSO instead of using the stock position fallback, and
returns whole stereo frames copied into the existing DMA space. Both
wrap segments are copied before updating the producer. No actual MPU
caller, new timer, or new native ownership entry is enabled. Host tests
exercise exact and guarded short writes, wrap, invalid or stopped
cursor, stale local adapter state, and unchanged producer/ring on refusal.
The stock AU API, fallback semantics, and hardware writes are unchanged.

This is not an owner or progress clock. Activation still requires one
validated ring producer across the whole copy, a non-reusable hardware
lifetime epoch, stable MIDI FIFO head/ticket, and a single combined SB/MIDI
output path. The hardware retirement and actual playback gates from
above remain separate; do not stage this as a native MPU candidate.


### Offline real-sink coordinator

The guarded ALi source and pinned TinySoundFont now run together in
`test_native_mpu_pcm.c`: the real counted writer operates on an
instrumented in-memory ring with mocked ports. A sole caller-owned slot
and non-reusable epoch reject a competing/stale owner. A bounded FIFO
pins complete events until the canonical block's final committed prefix;
late events stay queued and a partial STOP cannot publish stale state.
Zero or short writes do not reuse old Sound Blaster samples. The next
call mixes the pending MIDI-only suffix with fresh pre-rendered SB input.

This evidence proves the driver-facing boundary and absence of added
hardware IRQ acknowledgments in the host harness, not the product's
actual interrupt entry or single-producer arbitration. The unmodified
stock SNDISR/SB guest regressions continue separately. A real opt-in route
must put this coordinator under the existing native writer, with one
slot per actual ring, serialized guest command ingress, verified
hardware ownership/lifetime, and no second PCM or IRQ schedule. The
current FIFO tests complete MIDI channel events already parsed; they do
not activate an MPU-401 port, user application timing, or hardware playback.
