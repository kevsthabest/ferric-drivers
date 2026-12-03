# Optional DynaBook audio with VSBHDA

This is an experimental 32-bit external driver for the ALi M5451 (PCI 10B9:5451).
After VSBHDA checks for a resident Sound Blaster, `ALI5451.DRV` asks
`AUDPREP.JLM` (DDB FD0B, verb 002Bh) to initialize the codec, amplifier,
and PCI IRQ route. If the standalone provider is absent, the driver can
still use the matching integrated `FERRIC.JLM` path. The new module
only prepares the hardware; `ALI5451.DRV` and VSBHDA still own the
DMA ring, IRQ handler, AC'97 mixer, and Sound Blaster emulation.

## Build on Windows

From the Ferric repo in PowerShell, using the project's ferric-dos-build:gate0
image, run the following. The two dependency directories below must be fresh.

```powershell
$vs = Join-Path $env:TEMP vsbhda-d141496
$asm = Join-Path $env:TEMP jwasm-b6c61b3
git clone https://github.com/Baron-von-Riedesel/VSBHDA $vs
git -C $vs checkout --detach d14149613d26caa5680d65748c6b8ed0283a6d12
git clone https://github.com/Baron-von-Riedesel/JWasm $asm
git -C $asm checkout --detach b6c61b357e01d9068606db6b0f38d84132b7bce8
$drop = (New-Item -ItemType Directory -Force out/vsbhda).FullName
docker run --rm -v "${vs}:/vsbhda:ro" -v "${asm}:/jwasm:ro" -v "${PWD}:/src:ro" -v "${drop}:/drop" ferric-dos-build:gate0 sh /src/drivers/vsbhda/build.sh /drop
```

## Manual trial

Use a **copy** of the boot media, with JemmEx and a separate fresh profile
that does not load `FERRIC.JLM` or start Ferric audio. Stage the matching
`AUDPREP.JLM`, `VSBHDA.EXE`, `ALI5451.DRV` and `QPIEMU.DLL`.
Standalone preparation and integrated FERRIC refuse to coexist in this
version, so both cannot reset the same chip. The old profile can still
use the bundled `FERRIC.JLM` instead, not both at once.

```bat
CD \VSB
C:\JLOAD.EXE AUDPREP.JLM
C:\JLOAD.EXE QPIEMU.DLL
LH HDPMI32I.EXE -r
SET BLASTER=A220 I5 D1 H5 T6 P330
VSBHDA /DF:ALI5451.DRV /B2 /PS2048 /F48000 /OPL1 /SF:C:\SF2\MT32.SF2
```

For Sound Blaster Pro (`T4`) / 22 kHz fallback without a SoundFont, use:
```bat
SET BLASTER=A220 I5 D1 T4
VSBHDA /DF:ALI5451.DRV /B2 /PS1024 /OPL1
```

On the legacy integrated profile, `MIXER.COM` works live alongside VSBHDA (controlling the ALi M5451 AC'97 hardware volume via `FERRIC.JLM` verb `0x002A` and VSBHDA's SB Master / Voice / FM mixer via ports `0x224`/`0x225`). It does not control the standalone provider.

On a fresh boot, launch VSBHDA directly. Running VSBPREP first makes the
DynaBook answer the upstream DSP reset check and aborts installation.
Check that VSBHDA reports the ALI5451 and protected-mode and real-mode support.
For Transport Tycoon Deluxe, run its SOUNDRV.COM detection, then try digital
effects alone at 220/5/1 with four channels, followed by effects plus AdLib FM.
For Doom, listen for a single pistol shot decaying fully while music continues.
A repeating last fragment or loss of FM is a failed playback test. Reboot from
the regular media to return to Ferric audio.

Upstream documents Jemm 5.84+ with QPIEMU for real-mode traps and HDPMI32i
3.21+ for protected-mode games. This build uses the external module ABI in
[VSBHDA 2.1 source](https://github.com/Baron-von-Riedesel/VSBHDA/tree/d14149613d26caa5680d65748c6b8ed0283a6d12).

## Standalone scope and verification

- The standalone path accepts the recorded DynaBook SS 2000M PCI topology
  (ALi M5451 at 00:06.0, Toshiba subsystem 1179:0004, M1533 at 00:07.0).
- Once setup may have written registers, AUDPREP refuses retry and unload.
  Reboot between attempts; register rollback and live mode switching are
  not implemented. If the topology is absent, it refuses without starting
  setup and can unload.
- Build just the helper with `sh crates/ferric-audprep/build.sh`. The
  hardware preparation code is shared with the integrated path; the
  standalone binary does not contain the Ferric playback implementation.

### Standalone status contract

Verb `0x0022` writes the full 40-byte diagnostic snapshot after the
destination has passed validation. AX=0 means preparation is ready;
AX=1 means the snapshot is diagnostic only (including any partial
preparation state) and must not drive playback. A rejected destination
is not written. ALI5451.DRV checks AX before using the result.

When combining this branch with the CardBus slice (#7), reconcile
`Cargo.toml` and `Cargo.lock` to keep both sets of workspace packages.
The JLM loader guards are independently additive; verify both guards
and rerun the full host suite and target builds on the combined tree.

### Offline smoke

Build the bundle and run with the FreeDOS 1.4 Floppy Edition
`144m/x86BOOT.img` and the pinned Jemm archive / extracted HDPMI32i
from the repository Dockerfile. The script makes copies of the image
and does not attach any physical devices or networking.

```sh
python3 -B scripts/qemu_audprep_smoke.py \
  --boot-floppy /path/to/x86BOOT.img --jemm-zip /path/to/JemmB_v587.zip \
  --hdpmi /path/to/HDPMI32I.EXE --bundle out/vsbhda
```

- {completed} 264 serial Rust library tests, both i386 module builds,
  purity and read-only checks, and the pinned VSBHDA bundle build.
- {completed} FreeDOS/QEMU/Jemm verified both load orders, valid and
  invalid status buffers, and the actual VSBHDA backend selecting each
  provider and declining installation when no matching PCI audio is present.
- {open} Actual codec output, playback, IRQ pacing and the retained
  setup state still require a separate DynaBook qualification.
  No boot profile was changed and no device was accessed by this work.
