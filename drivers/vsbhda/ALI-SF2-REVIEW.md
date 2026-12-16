# Standalone ALi hardware SoundFont preview

The known-good built-in hardware MIDI bank stays the default for
`/FALIMIDI`. An optional compiled bank lets the M5451 play samples from a
SoundFont on the same ordinary hardware voices, with SB16 PCM on Voice 0.
No software MIDI renderer, DOS reads, or allocation in the interrupt.

## Load an SF2 directly (recommended)

On a separate cold bench boot, use the matched FRES, ALIASET and QPIEMU
files and `C:\VSBTEST\HDPMI32I.EXE -r` (3.24). Keep the SoundFont path
short or run from the directory containing it so the DOS command fits.

```bat
SET BLASTER=A220 I5 D1 H5 T6 P330
VSBHDA /FALINATIVE /FALIMIDI /SF:MT32.SF2 /P330 /I5 /D1 /H5 /T6 /B2 /PS2048 /F48000 /OPL1
```

Expect `ALIMIDI: hardware bank ready (direct SF2, port 330h)`. To switch
banks, fully power off, boot the bench again and change only the filename.
Unknown or oversized inputs (over 24 MiB per SF2 or compiled bank) refuse
before playback. The startup compiler uses temporary memory, then frees it;
only the checked hardware sample bank stays pinned. Without `/FALIMIDI`,
`/SF:` still uses software rendering.

## Optional: prepare a reusable cache on a host

Use the same pinned TinySoundFont header as the VSBHDA build
([source d1414961](https://github.com/Baron-von-Riedesel/VSBHDA/tree/d14149613d26caa5680d65748c6b8ed0283a6d12)).
With a C11 compiler, from the Ferric repository root:

```sh
mkdir -p /tmp/sf2ali-tsf
python3 drivers/vsbhda/prepare_sf2ali_tsf.py /path/to/VSBHDA/src/tsf/TSF.H /tmp/sf2ali-tsf/TSF.H
cc -std=c11 -O2 -I/tmp/sf2ali-tsf drivers/vsbhda/sf2ali.c -lm -o sf2ali
./sf2ali MT32.SF2 GAME.ASB
```

To check a SoundFont without writing a bank:

```sh
./sf2ali --inspect YAMAHA.SF2
```

This reports the flattened region total, largest bank/program and projected
ASB bytes, then checks admission for the 24 and 32 MiB live loader modes.
It uses the actual converter's deduplication and projection rules. The
2048-region and 128-region-per-preset limits apply in either mode. A pass
does not guarantee that all notes fit the live voice budget or that DOS
has enough free extended memory. Nothing is written by inspection.
For an unsupported region, the host build also reports the preset, exact
SF2 sample ID/name, and the sample and loop offsets seen by the converter.

Use `./sf2ali --trial4096 YAMAHA.SF2` to encode and validate in memory under
an experimental 4096-region cap. The per-preset and byte limits still apply.
No ASB is written, and a trial pass does not imply the current DOS driver
will accept the bank or that every note fits within its eight-layer limit.

Only convert local banks you trust. The tool uses VSBHDA's TinySoundFont
to resolve presets/instrument zones and won't overwrite an existing file.
It preserves 16-bit samples, tuning, key/velocity layers, and percussion
bank 128. This first ALi backend does not duplicate SF2 envelopes, stereo
pan, filter/modulation/FX, exclusive groups, or sustained release tails.
For looped regions it plays the sustain loop directly (no attack prefix):
the existing ALi loop wraps to the base of each DMA sample. Out-of-range
pitches saturate; long samples are box-filtered down to fit the hardware
length field. Unsupported sizes/layouts are refused. The converter’s bank size cap is 32 MiB; the default DOS loader still
admits 24 MiB. Both have 2048 regions, 128 per preset, 65536 frames per sample, and
eight layers per note. If a note asks for more layers than the hardware
voice scheduler can admit, it is refused rather than half-played.
Do not treat the preview as a substitute for software /SF rendering
where faithful interpretation is required.

## Optional cache playback

Copy the matched review bundle and GAME.ASB in a fresh directory. Cold boot
the bench, preserve both daily profiles and use the known-good
`C:\VSBTEST\HDPMI32I.EXE -r` (3.24), after FRES, ALIASET and QPIEMU.
Keep the path short for the DOS command tail:

```bat
SET BLASTER=A220 I5 D1 H5 T6 P330
VSBHDA /FALINATIVE /FALIMIDI /FABANK:GAME.ASB /P330 /I5 /D1 /H5 /T6 /B2 /PS2048 /F48000 /OPL1
```

Expect `ALIMIDI: hardware bank ready (SoundFont ASB1, port 330h)`.
A missing/invalid bank refuses before arming Voice 0; there is no silent
fallback. With the same Doom test as #202, listen for GM instruments,
percussion and SB16 effects at full speed first. The host tests use the
self-authored SoundFont fixture to check real converted sample offsets,
pitch and that Voice 0 isn't reprogrammed. QEMU cannot qualify ALi playback.

No live unload: the disk file is read only during startup into a separate
bounded locked XMS allocation. The runtime validates metadata, pitch,
sample lengths, padding and DMA bounds before admission. IRQ note dispatch
only consults that pinned bank. As with the built-in hardware mode, power
off after a retained-state error; do not retry in the same boot.

## Optional second SoundFont, without rebooting between games

Add `/FSALT:TWO.SF2` to the hardware MIDI launch above. The first slot is
the bank selected by `/SF:` (or the built-in bank if omitted). The other
slot is always a directly loaded SF2. Use short paths and the default SB
base of 220h. There is no conversion or separate resident helper.

After leaving a game, run `ALIBANK` for status, or `ALIBANK 1` /
`ALIBANK 2` to select. The command only queues a request; the audio IRQ
will acknowledge it after stopping and verifying the MIDI voices,
dropping old queued MIDI, and resetting the MIDI channel state. Only
launch the next game after the expected active slot appears. If the
command times out, check status rather than retrying blindly. A failed
stop refuses the switch, keeps both banks pinned, and disables further
hardware MIDI work for this boot; power off before trying again.

The Sound Blaster mixer/Voice 0 stays active. The two locked sample banks
stay in memory until cold power-off. Arbitrary new file loading without a
boot, swapping mid-game, and software SF2 hot swapping are not supported.

## Optional on-demand mode for a folder of SoundFonts

Start the matched build with `/FALIVE` instead of `/FSALT:` on the bench.
Leave real- and protected-mode traps enabled at base 220h. Slot 1 begins
with `/SF:NAME.SF2` if provided, otherwise the built-in bank. This mode
reserves two 24 MiB XMS windows. Keep existing live/production profiles
unchanged until attended hardware testing succeeds.

At the DOS prompt after exiting a game, run these from the staged bundle
directory, using an 8.3 filename:

```bat
ALIFONT
ALIFONT MT32.SF2
```

The first command lists `C:\SF2\*.SF2`; the second selects a file without
preloading it at boot. To use another directory, run
`VSBHDA /FLOAD:D:\BANKS\NAME.SF2`. Wait for the active-slot confirmation
before relaunching. `ALIBANK` can read the active slot; the fixed-bank
`ALIBANK 1/2` controls are disabled in on-demand mode.

The foreground command prepares the input in temporary memory, uses one
XMS Move to copy it into the resident inactive window, and requests a
verified voice stop. It never lends the resident driver a pointer to its
own transient memory. The old bank remains active if preparation,
transfer, or validation fails. No DOS reads, allocations, or large copies
run in the audio IRQ. On-demand loading is not meant for use inside a game.

### HDPMI 3.24 startup regression

The [unmodified pair probe](https://github.com/kevsthabest/ferric-drivers/actions/runs/49718194541/job/153155004763)
on HX 2.24's BIN/HDPMI32i.EXE (SHA-256
`5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058`)
faulted inside the second bank map. The first VM fault read an absent
page table at FFC09000 (`26 8B 17`). The subsequent cleanup fault read
the same address with `26 8B 07`. Only the latter instruction was reported
on the DynaBook, at FFC03000. The first laptop fault remains unknown.

In [HX searchregion](https://github.com/Baron-von-Riedesel/HX/blob/v2.24/Src/HDPMI/I31MEM.ASM#L1392-L1478),
an adjacent mapping can extend an existing region and call
[pm_mapphysregion](https://github.com/Baron-von-Riedesel/HX/blob/v2.24/Src/HDPMI/PAGEMGR.ASM#L374-L421)
directly. That path skips the fresh allocation's page-table setup.
A locked but unmapped trailing 4 KiB page on each live allocation
(PCM and two banks, 12 KiB overhead total) separates physical mappings
regardless of allocation order. Both 24 MiB payloads remain mapped from
offset zero. XMS handle checks include padding, DMA and copies exclude it.
Use the matched foreground and resident builds together.

The 256 MiB VM checks every payload page and copies a compiled fixture.
A separate disposable PAIRTSR.EXE build takes the same memory setup
through the upstream DOS TSR tail and starts another DPMI client.
It skips card detection, port hooks, real IRQ delivery and audio playback.
