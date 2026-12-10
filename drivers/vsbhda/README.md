# Optional DynaBook audio with VSBHDA

This is an experimental 32-bit external driver for the ALi M5451 (PCI 10B9:5451).
After VSBHDA checks for a resident Sound Blaster, ALI5451.DRV asks FERRIC.JLM (AX=002Bh) to initialize the codec, amplifier and PCI
route. ALI5451.DRV then supplies a signed 16-bit stereo DMA ring on voice 0,
acknowledges the hardware interrupt and exposes the AC'97 mixer. VSBHDA supplies
the game's DSP, DMA, virtual IRQ and OPL emulation. The game sees IRQ 5 and the
PCI device uses IRQ 11. Each hardware half-ring is one /PS period in bytes.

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

Use a **copy** of the boot media. On that copy place the generated FERRIC.JLM
where Menu 1 loads it and put the other four files in C:\VSB. Boot Menu 1,
which supplies JemmEx, FERRIC.JLM and HDPMI32i. Start from a fresh boot with
AUDPROBE /SB inactive. The old JLM lacks the preparation call. Menu 2 starts
Ferric's own sound emulation automatically.

```bat
CD \VSB
C:\JLOAD.EXE FERRIC.JLM
C:\JLOAD.EXE QPIEMU.DLL
LH HDPMI32I.EXE -r
SET BLASTER=A220 I5 D1 H5 T6 P330
VSBHDA /DF:ALIDET.DRV /B2 /PS2048 /F48000 /OPL1 /SF:C:\SF2\MT32.SF2
```

For Sound Blaster Pro (`T4`) / 22 kHz fallback without a SoundFont, use:
```bat
SET BLASTER=A220 I5 D1 T4
VSBHDA /DF:ALIDET.DRV /B2 /PS1024 /OPL1
```

`MIXER.COM` works live alongside VSBHDA (controlling the ALi M5451 AC'97 hardware volume via `FERRIC.JLM` verb `0x002A` and VSBHDA's SB Master / Voice / FM mixer via ports `0x224`/`0x225`).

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


## Optional standalone provider compatibility probe

Build with the existing VSBHDA/JWasm revision pins and
`FERRIC_VSBHDA_PREVIEW=1` (pass `-e FERRIC_VSBHDA_PREVIEW=1` to Docker).
The normal ALI5451.DRV is unchanged. The additional ALIPREV.DRV accepts only
the FD0D ALIAUD preview ABI over HDPMI's V86 far-call interface. It restores
the three borrowed DOS scratch bytes after JLOAD lookup, checks the exact
version and reports the provider grade, and always returns no sound card.
It never claims a playback lease, allocates DMA, starts a voice, or falls
back to FERRIC.JLM. Recognition is not activation.

Use the emulator smoke with the preview build drop and pinned HDPMI32I.EXE:

    python3 crates/ferric-audio-provider/qemu-smoke.py /tmp/freedos-jemm.img out/FERRIC.JLM \
        --vsbhda-dir out/vsbhda --hdpmi /tmp/HDPMI32I.EXE

The second boot exercises the unmodified VSBHDA loader before ALIAUD
loads, twice while the read-only provider is loaded, and after unloading
it. Playback and hardware recipe binding are intentionally unavailable.

### Standalone ALi lease (host model only)

`alilease.h` prototypes the consumer handoff without touching the existing
ALI5451.DRV or ALIPREV.DRV builds. It is not a DOS ABI and contains no native
DMA, interrupt installation or codec I/O. A future adapter must obtain a
fresh, single-use playback grant from a provider, prove that the DMA ring
is pinned and the IRQ handler installed, and prove the entire ring is
addressable by both the platform and the 30-bit device. A codec-only report
is never such a grant. A stop receipt is meaningful only from a trusted
adapter able to prove voice idle, bus mastering off, IRQ masked and writes
drained for that exact ring. Until then, ambiguous arm/stop retains state and
does not authorize unpinning or unloading.

Run the synthetic checks with:

    cc -std=c99 -Wall -Wextra -Werror -pedantic drivers/vsbhda/test_alilease.c -o /tmp/test-alilease
    /tmp/test-alilease

### DOS rehearsal of the standalone handoff (no sound)

`FERRIC_VSBHDA_MODEL=1` builds the optional `ALIMODEL.DRV`. The normal
driver and preview remain unchanged. In a disposable FreeDOS/QEMU boot,
`ALIMODEL.DRV` uses VSBHDA's ordinary external driver loader and HDPMI's
V86 path to query `ALISIM.JLM`, built with
`sh crates/ferric-audio-provider/build-rehearsal.sh`. The entry accepts
only the model verbs `4D00h` and `4D01h` and publishes a distinct model
marker. The provider runs the cold resource transaction in memory; the
consumer runs the lease checks on synthetic data and always returns
“no card.” Missing, inventory-only and codec-only providers do not
satisfy the rehearsal ABI. No actual FD07 claim, PCI/PIC write, codec
access, interrupt handler or DMA ring is involved. Do not install these
fixtures in a working boot profile.

### Guarded loader review build

`FERRIC_VSBHDA_GUARDED_REVIEW=1` instruments the pinned VSBHDA loader in its
private build directory; the default loader and integrated ALI5451 build
do not change. The review executable's `/FGTEST` runs synthetic admission
and teardown cases before device detection. It never selects a native
guarded backend and is not a hardware package.

The loader owns the transition from an installed handler and a verified
pinned/routed DMA ring with IRQ masked to a positive arm acknowledgement.
A clean refusal can unwind; a possibly mutating refusal keeps ownership.
Uninstall runs the separate checked stop before tearing down the handler
or releasing the ring. Ambiguous stop is sticky and does not retry. The
native adapter must validate pre-existing or cold-start resources, provide
persistent control transport after the install-time DOS scratch is freed,
and prove actual quiescence. None of that is granted by the synthetic test.

The standalone review build also compiles the M5451 voice 0 adapter and
its protected-mode port transport without linking either into ALISTAND.
The voice code checks the current broker-backed route, handler, and
pinned ring before any writes. It programs the ring with bus mastering
off, checks the programmed address and PCI command readback, then issues
START last. IRQ unmasking remains a loader operation. Tests inject a
failure at every write and verify no implicit retry or release.

For a first attended game run, use a session-owned ring retained until
full power-off rather than claim a safe hot unload. The quiet helper can
mask device and host IRQ, request STOP, and clear PCI bus mastering, but
returns a teardown veto even if readback succeeds. Register names match
the [Linux ALi driver](https://code.googlesource.com/linux/torvalds/linux/+/bfdc0edd11f9501b891a069b5bbd3b16731941e1/sound/pci/ali5451/ali5451.c)
and the existing Ferric playback path; register readback is not DMA-drain
evidence. No native FD0B admission or protected-mode ownership is implied.

The held ALIASET review provider (ABI 1.1) also reports an already
prepared codec route through a scalar V86 call (AX=5, CX=524Fh). The
consumer checks the exact provider version, reply marker, aligned I/O
range, IRQ 11 and revision 1. The route read uses the same far pointer
as the initial provider lookup; it does not access the DOS scratch after
lookup. Status 2 or 3 with empty address fields means no admissible
route. A successful status is codec-only: no PCI mastering, IRQ unmask,
DMA ticket or ring grant. The loader still never installs ALISTAND.
