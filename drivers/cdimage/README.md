# Ferric CD images: data-track preview

CUE2ISO exports the first data track of a single-BIN mixed-mode image to a
**new, data-only ISO**. It does not mount a CUE directly and does not play
CD audio. Preserve the original BIN/CUE. An existing ISO needs no conversion.

## Use on FreeDOS

With the FreeDOS SHSUCD suite installed, use a fresh DOS session and a free
drive letter allowed by LASTDRIVE. For example:

```bat
CUE2ISO C:\GAMES\GAME.CUE C:\GAMES\GAME.BIN C:\GAMES\GAME.ISO
SHSUCDHD /F:C:\GAMES\GAME.ISO
SHSUCDX /D:SHSU-CDH /L:R
DIR R:\
```

Point the installer or game's CD directory at R:. Keep the game installed on a
writable drive. If it asks for a music device, use its other music options
if offered: this ISO only supplies the files. Reboot to clear this test mount
rather than changing any daily boot profile.

The first preview accepts a single FILE BINARY with first track MODE1/2352
and optional raw AUDIO tracks. Multiple files, synthesized PREGAP/POSTGAP
and MODE2 are explicitly out of scope. The caller selects the BIN directly;
the program never opens a pathname taken from the CUE and never overwrites
the output. Use a local backing drive and enough space for the cooked ISO.
SHSUCDHD and SHSUCDX are external dependencies and are not bundled here.
See [SHSUCD Image documentation](https://github.com/adoxa/shsucd/blob/28c489fa8ff2cec230cf6dd1bbbe56279b3da81c/image.txt).

## Build and verify

From this directory with a C99 host compiler and Python 3:

```sh
cc -std=c99 -Wall -Wextra -Werror -pedantic cdimage_parser.c test_cdimage.c -o cdcheck
./cdcheck
cc -std=c99 -Wall -Wextra -Werror -pedantic cdimage_parser.c cue2iso.c -o cue2iso
python3 test_cue2iso.py --exe ./cue2iso
```

With Open Watcom set up for DOS, in this directory:

```sh
wcl -q -bt=dos -3 -wx -fe=CUE2ISO.EXE cdimage_parser.c cue2iso.c
```

Use `python3 test_cue2iso.py --fixture-dir fixture` to create a tiny mixed-mode
disc, an expected cooked ISO, and the source CUE. After conversion in FreeDOS,
compare the ISO with EXPECTED.ISO. A mount smoke test reads MARKER.TXT from
the assigned CD drive.

## What's required for in-game CD music

The intended end state is a single mounted CUE exposed through a DOS CD-ROM
device and MSCDEX-compatible API. The game will use the assigned letter for
data and will send its usual track, play, pause and stop requests; there
should be no separate player to operate. The parser already exposes track
boundaries and raw audio sectors. A resident adapter still needs to expose
the table of contents and playback state, and provide CD PCM to the ALi
backend without DOS file I/O in the audio interrupt or replacing the
Sound Blaster effects stream. Start with a bounded, preloaded audio track
before promising full-disc streaming. A real mixed-mode game should prove
track transitions and simultaneous Sound Blaster effects before release.
