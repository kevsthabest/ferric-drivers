# Audio — ALi M5451, Sound Blaster / OPL, SoundFont

Audio support resident in the core JLM, for the **ALi M5451**
AC'97 controller (`10B9:5451`). This page records the facts —
what the code is, where its register knowledge came from, and how
clients reach it. It makes no readiness claims beyond pointing at
the hardware evidence in the
[support-matrix excerpt](../hardware/SUPPORT-MATRIX-EXCERPT.md).

## Pieces

- **`crates/gate1-svc/src/ali5451.rs`** — the M5451 AC'97 backend:
  controller bring-up, voice playback, mixer. Verbs `0x0020`
  (init), `0x0021` (chime test), `0x0022` (status), `0x0023`
  (stop/mute), `0x0025` (volume), `0x0029` (IRQ service), `0x002A`
  (mixer levels), `0x002B` (external driver codec + PCI IRQ prepare).
- **`drivers/vsbhda/`** — standalone 32-bit external backend
  (`ALI5451.C` -> `ALI5451.DRV` / `ALIDET.DRV`) for upstream
  [VSBHDA](https://github.com/Baron-von-Riedesel/VSBHDA) v2.1. Calls
  `FERRIC.JLM` verb `0x002B` during detection to bring up the ALi
  M5451 codec, amplifier, and PCI IRQ 11 route, then hands voice 0
  DMA and AC'97 mixer control directly to VSBHDA (supporting SB16,
  48 kHz mixing, OPL3 FM, and MPU-401 TinySoundFont `.SF2` playback).
  See [`drivers/vsbhda/README.md`](../../drivers/vsbhda/README.md) for
  build and usage instructions.
- **`crates/gate1-svc/src/sb_opl.rs`** — Sound Blaster Pro
  (`0x220`) and AdLib/OPL2/OPL3 emulation presented to DOS
  programs through I/O traps, plus MPU-401 support. Verbs
  `0x0024` (start resident SB/OPL), `0x0026` (PM32 I/O trap
  bridge), `0x0027`/`0x0028` (diagnostics).
- **`crates/gate1-svc/src/sf2.rs`** — a SoundFont (`.SF2`) loader
  that stages banks in XMS memory. Verbs `0x0040`–`0x0044`
  (begin load, copy, parse/activate, unload, status).

Clients (in `crates/cbprobe`): **AUDPROBE.COM**, **MIXER.COM**
(controls AC'97 Speaker via verb `0x002A` and syncs live Sound
Blaster Master/Voice/FM levels over ports `0x224`/`0x225` so it
works under both VSBHDA and `AUDPROBE /SB`), **SF2LOAD.COM**.

## Provenance

Facts only, per the code's own headers and `NOTICES.md`:

- `ali5451.rs` register definitions and reset sequences were
  verified against the Linux `ali5451.c` driver (GPL-2.0).
- SBEMU (GPL-2.0-only) is a listed design reference for the Sound
  Blaster emulation work.
- `sb_opl.rs` presents its synthesizer as an original
  implementation.

## Standalone cold boot (offline model)

The archived cold DynaBook reports BAR0 = 1, PCI command = 0, and
interrupt line = 255; the already-configured ALIASET build correctly
refuses that input. The cold transaction in
`ferric-audio-core::cold_start` instead models how to reach the existing
codec recipe without Ferric.JLM:

1. Match the Toshiba rev-01 endpoint, unique M1533, BIOS PIRQ entry and
   disabled endpoint. Require proven D0, an already masked IRQ11, and
   independently verified exclusive I/O range, PIRQ and IRQ11. The
   broker claims are an additional check, not proof of physical decode.
2. Claim both PCI functions, the full 256-byte I/O range and IRQ11.
   Recheck the snapshot and exclusivity before each write. Assign the
   proven BAR, route IRQ11, set its line and trigger mode while masked,
   then enable only I/O decode. Preserve unrelated bits. Never unmask
   the PIC, enable PCI bus mastering or hand out a playback grant here.
3. Read back each step, then check that no voice interrupt is enabled.
   Before any attempted write, clean refusal rolls claims back in
   reverse. Following any possibly mutating write, ambiguity retains
   claims; it does not retry or speculate about restoration.

No address is guessed. The integrated driver's fallback 0xE400 and
the archive's later 0xED00 assignment are not proof of a vacancy in
a different boot. The PIRQ selector mapping is corroborated by the
[Linux ALi router implementation](https://code.googlesource.com/linux/torvalds/linux/+/65aa7e342a988efee372e1e5fa8ed8b88fd4f949/arch/x86/pci/irq.c).
There is no native resource-witness/transport in this change. In
particular, a shared or pending IRQ11 or a device not already in D0
cannot be used by the model. The result stops before codec reset and
does not replace VSBHDA's DMA and IRQ ownership requirements.

### Cold resource transport

The review provider implements typed native PCI/ELCR writes for the ordered
resource transaction. It keeps the byte-wide interrupt line separate from
the pin, the word-wide PCI command separate from write-one-to-clear status,
and checks the live state and exclusive resource witness before writing.
After taking the four claims it enters the codec setup under those claims,
without recursively registering a second owner. It never takes bus master.

Only the observation half has a DOS entry point (`ALISCHK /C`). Status 6
reports the exact unassigned cold shape, not exclusive I/O/IRQ ownership and
not permission to initialize. Status 1 is wrong/absent hardware and 3 is an
existing Ferric core. The write half is not callable from DOS: it needs a
reviewed live witness for the entire I/O range, the PIRQ, and IRQ11. No
address is guessed and no playback package is made.

### SoundFont and General MIDI

The guarded VSBHDA build requires its existing virtual MPU-401 and
TinySoundFont support. For General MIDI, use `/P330 /SF:<path-to-your-bank.SF2>`
(the existing `/P300` alternative is also accepted). Select General MIDI
or MPU-401 at hexadecimal port 330 in the game, separately from its
Sound Blaster digital-effects settings. Reuse the same SF2 file as the
working boot if desired; do not use the integrated `SF2LOAD` program
against standalone VSBHDA. A requested bank with no supported MPU port,
or a bank the renderer cannot load with a preset, refuses before IRQ
installation instead of silently starting without the bank.

The guarded DOS review harness feeds MIDI bytes to the actual VMPU and
checks that a generated one-preset SF2 renders nonzero PCM. Missing and
invalid banks must refuse. That is software synthesis evidence only:
standalone hardware playback is held, and an attended game still must
demonstrate MIDI music and digital effects separately after admission.

### Read-only cold route observations

`ALISCHK /E` asks the review provider for two equal snapshots of the exact
Toshiba M5451/unique M1533 and its validated BIOS PIRQ entry. It does not claim
resources, access codec ports, enable bus master, or change PCI configuration
data, PIC, ELCR, or IRQ handlers. The PCI address selector is restored after
each data read.

- `BAR0`: full endpoint BAR0; `CMDPIN`: high byte PCI pin, next byte line,
  low word PCI command.
- `ROUTE`: raw matched router dword. `ROUTEMETA`: low byte router register,
  next byte selector bit shift, next byte M1533 devfn on bus 0, bit 24 D0.
  The target selector is `(ROUTE >> shift) & 0xF`.
- `PICELCR`: high byte ELCR, low byte slave PIC mask (IRQ11 is bit 3 in both);
  `IRQ11VEC` is the separate DOS query of the conventional real-mode vector
  73h after the snapshot, not evidence about protected-mode handlers.
- Status 0 means observations only. Status 1 is absent/wrong endpoint ID;
  2 is unsupported/unstable exact inputs; 3 is integrated core resident;
  7 is review setup already touched. No success report is emitted on refusal.

This does not discover every active PIRQ/IRQ11 sharer, establish vacancy of
an I/O range, prove an idle DMA engine, or hand out a playback lease. Use
it to narrow those checks on the same boot, not as permission to initialize.

Use a complete same-boot `PCIEVID.COM` capture as a separate cross-check,
without modifying or probing the range. Offline, run:

```sh
python3 scripts/audit_audio_pcievid.py --io-base <candidate-base> PCIEVID.TXT
```

Supply the proposed aligned 256-byte range from the review, not a default
derived from this command. The report lists other PCI functions that declare
IRQ11 without the PCI disable bit, report a pending interrupt, or have a
decoded I/O BAR base inside that range. Its result is always
`ownership_not_established`, even with no flagged rows. The capture does not
size BARs, cover buses beyond 04, or establish firmware/legacy reservations
or actual IRQ ownership. A historical DynaBook inventory
[records IRQ11 sharing](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/SUPPORT-MATRIX.md);
keep network, USB and audio runs in separate boots and reconcile the live
observations instead of assuming the old declaration means an active handler.

### Observation-only package

The hosted `ali-route-observation` artifact contains a separately hashed
`ALIEVID-ROUTE.zip`: `ALIEVID.JLM` (FD0D ABI 0102), its matching `ALISCHK.COM`,
`PROVENANCE.TXT`, and `SHA256SUMS`. Use the inner ZIP hash and member hashes;
the Actions wrapper ZIP is not the inner ZIP. This is not the ALIASET review
provider. Production/default builds are untouched. The evidence provider
exposes inventory and `/E` only, and the historical setup and playback verbs
both refuse. QEMU's direct refusal test is not in the ZIP.

For an attended capture after approval, boot the isolated DOS profile with
no FERRIC.JLM or other FD0D provider loaded. Load only `ALIEVID.JLM` with JLOAD
and run its paired `ALISCHK /E`; preserve the whole output. This is observation,
not sound setup or a game-ready package.

The evidence-only client accepts `ALISCHK /E` and `ALISCHK /e` (and either
case of `/G` for inventory grade). Status 8 is a bad option or an unexpected
provider reply; it is not an ALi route observation. Older #156 builds accept
uppercase switches only. Additional option characters still refuse.
