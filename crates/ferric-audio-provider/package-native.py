#!/usr/bin/env python3
"""Seal the opt-in native sound candidate without integrated drivers or fonts."""
import hashlib
import os
import re
import sys
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

fres = Path(sys.argv[1])
out = Path("out/ali-native-release")
out.mkdir(parents=True, exist_ok=True)
head = os.environ["FERRIC_SOURCE_HEAD"]
built = os.environ["GITHUB_SHA"]
run, attempt = os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"]
if not all(re.fullmatch(r"[0-9a-f]{40}", x) for x in (head, built)):
    raise SystemExit("Need exact head and build commit")
if not (run.isdecimal() and attempt.isdecimal()):
    raise SystemExit("Need exact hosted run and attempt")
paths = {
    "ALIASET.JLM": Path("out/ALIASET.JLM"),
    "VSBHDA.EXE": Path("out/vsbhda/VSBHDA.EXE"),
    "FRES.JLM": fres / "FRES.JLM",
    "ALITRACE.COM": Path("out/vsbhda/ALITRACE.COM"),
    "ALIBANK.COM": Path("out/vsbhda/ALIBANK.COM"),
    "ALIFONT.BAT": Path("drivers/vsbhda/ALIFONT.BAT"),
    "QPIEMU.DLL": Path("out/vsbhda/QPIEMU.DLL"),
}
members = {name: path.read_bytes() for name, path in paths.items()}
if (b"FALINATIVE" not in members["VSBHDA.EXE"]
        or b"ALIKICK: lba=" not in members["VSBHDA.EXE"]
        or b"FALITRACE" not in members["VSBHDA.EXE"]
        or b"FALIMIDI" not in members["VSBHDA.EXE"]
        or b"FABANK:" not in members["VSBHDA.EXE"]
        or b"direct SF2" not in members["VSBHDA.EXE"]
        or b"FSALT:" not in members["VSBHDA.EXE"]
        or b"FALIVE" not in members["VSBHDA.EXE"]
        or b"FALIVE32" not in members["VSBHDA.EXE"]
        or b"FLOAD:" not in members["VSBHDA.EXE"]
        or b"active slot" not in members["ALIBANK.COM"]
        or b"ALITRACE v1:" not in members["ALITRACE.COM"]
        or b"ALIREFILL v1:" not in members["ALITRACE.COM"]
        or b"ALIASET " not in members["ALIASET.JLM"]
        or b"FRES    " not in members["FRES.JLM"]
        or hashlib.sha256(members["FRES.JLM"]).hexdigest() !=
        (fres / "FRES.sha256").read_text().strip()):
    raise SystemExit("Candidate identities do not match")
members["README.TXT"] = """DynaBook SS2000M standalone ALi M5451 game audio candidate
No physical audio success is claimed by the emulator run.

Use a separate attended DOS boot. Leave Option 1 and its files untouched.
Requires the existing known JemmEx/HDPMI32I setup; no FERRIC.JLM, other FD0D
module or other Sound Blaster emulator in this boot. Run from a fresh
directory after verifying SHA256SUMS. Load one copy of the pinned FRES.JLM
and ALIASET.JLM via JLOAD. Load the matching QPIEMU.DLL before HDPMI.
Use the known-good C:\\VSBTEST\\HDPMI32I.EXE -r (v3.24 on the DynaBook).
Do not use the root copy from the bench boot (v3.20); VSBHDA needs v3.21+.
Set BLASTER=A220 I5 D1 H5 T6 P330 and run:
  VSBHDA /FALINATIVE /FALIMIDI /P330 /I5 /D1 /H5 /T6 /B2 /PS2048 /F48000 /OPL1
That command without a file selects the built-in bank. Add /SF:MT32.SF2
to load a local SoundFont once at DOS startup, directly to hardware sample
memory; no WSL tool or cached file is needed. To swap banks use a fresh
boot and change the filename, or preload a second SF2 via /FSALT:OTHER.SF2.
With two banks loaded at base 220h, run ALIBANK 1 or ALIBANK 2 from the
DOS prompt after exiting your game, then relaunch the game. ALIBANK alone
reports the active slot. Both banks stay locked until power-off. Do not
launch a game on an unconfirmed switch; check ALIBANK status again.
Alternatively add /FALIVE instead of /FSALT to load banks on demand.
This reserves two 24 MiB XMS windows by default. Use /FALIVE32 instead
to reserve two 32 MiB windows (64 MiB XMS plus temporary loading memory).
This build accepts up to 4096 regions per bank; the per-preset and per-note
limits are unchanged. Use ALIFONT and VSBHDA from this same bundle.
At the DOS prompt in this package
directory, ALIFONT lists C:\\SF2 SoundFonts; ALIFONT NAME.SF2 switches to
that file. You can also use VSBHDA /FLOAD:C:\\SF2\\NAME.SF2 directly.
A bad file or failed transfer leaves the old bank active. Only start
a game once ALIFONT confirms the switch. Omit /MV and /FALINOTE.
Optional /FABANK:GAME.ASB selects a preconverted hardware SoundFont. Use
the sf2ali host converter described in drivers/vsbhda/ALI-SF2-REVIEW.md.
This is a test candidate for the ALi wavetable subset, not exact SF2
rendering or a new software synthesizer. The software /SF path remains
available separately without /FALIMIDI.
/DF is not allowed with /FALINATIVE. This build uses the
known existing ED00/IRQ11 route; a cold/unrouted or busy controller
refuses. It does not reset a cold codec or move PCI/IRQ resources.
This candidate applies the Option 1 controller defaults only on its
reserved, verified-idle controller: GLOBAL_CONTROL=80000001h and
VOLUME=00000000h. On the DynaBook startup capture these had read
00000000h and 00008080h while the playback cursor stayed at zero.
Unexpected defaults or failed readbacks refuse playback. This build also
matches Option 1's audio-function PCI config at 44h (only on the reserved,
verified-idle M5451). It preserves the other fields and changes neither
the bridge nor the IRQ route. After admission the build pulses only
the audio function's reset bit and verifies release, then reapplies
the local defaults. Unknown state or failed readback stops before voice 0.
Do not retry or reboot warm after a reset refusal; power off.

For a silent-output diagnostic, add /FALITRACE to the same VSBHDA
command (leave the emulated base at 220h). Save the ALIKICK startup lines:
they record the physical voice after START and before unmasking IRQ11.
The final line records the voice-0 LBA and ESO/delta register readbacks.
FFFFFFFF marks unavailable values; no voice is selected by the probe.
'moved' can detect cursor activity even if the two endpoint values match.
The observation is bounded and does not touch the ring, registers, or
interrupt masks except for reads. No game is needed for this startup check.
If ALIKICK reports moved=1 and returns to DOS normally, continue to one
game in the same boot. If it reports moved=0, or startup refuses, save
the startup lines and stop; do not launch a game in that boot.
For playback diagnostics, run ALITRACE.COM at the DOS
prompt before and after a single short game session, not inside the game.
Save ALITRACE v1 and ALIREFILL v1 before and after the game.
ALIREFILL v1 contains three little-endian 32-bit cumulative counts:
invalid state, geometry or cursor; producer equals cursor; and insufficient
safe space for the full request. For each count subtract before from after.
A short window now copies only the whole stereo frames that fit, preserving
the same safety gap. A zero-frame result still leaves the producer untouched.
The third counter includes short writes and zero-frame refusals; compare
with the ALITRACE PCM block delta in the same boot. A remaining nonzero
count does not mean the entire block was dropped.
For the scratchy-SFX check use full speed, turn game MIDI off, and leave
SB16 effects at A220 I5 D1 H5. Record whether the scratchiness reproduces.
 Bytes in order: raw-CSO validity (one byte),
raw CSO (two bytes), accepted voice-0 IRQs, PCM writes, and PCM writes
containing nonzero bytes (four bytes each). All multibyte fields are
little-endian. This observes the actual PCM handoff and does not inject
a tone, change the mixer, or modify the DMA buffer.

In a DOS game, test Sound Blaster digital effects and General MIDI at the
same MPU port separately. Listen for actual audio; exit to DOS and
relaunch once without reloading VSBHDA. Record the exact startup result
and note any silence, distortion, hang, or regression. After opening a
native session do not unload or reboot warm; full power-off is the clean
exit. If the loader reports retained resources, stop and power off. Do
not retry this build in the same boot. An emulator PASS does not verify
speaker output, firmware startup state, or simultaneous peer IRQ traffic.
""".replace("\n", "\r\n").encode("ascii")
members["PROVENANCE.TXT"] = (
    "mode=standalone-native-game-audio-candidate; not hardware-qualified\r\n"
    f"source_head={head}\r\nbuild_commit={built}\r\n"
    f"workflow_run={run}\r\nworkflow_attempt={attempt}\r\n"
    "fres_source=5cc9048e5c8e6ee5d3f90f8e0d260501608cf347\r\n"
    "vsbhda_source=d14149613d26caa5680d65748c6b8ed0283a6d12\r\n"
).encode("ascii")
members["SHA256SUMS"] = "".join(
    f"{hashlib.sha256(data).hexdigest()}  {name}\n"
    for name, data in sorted(members.items())
).encode("ascii")
archive = out / "ALI-NATIVE-GAME.zip"
with ZipFile(archive, "w") as z:
    for name, data in sorted(members.items()):
        info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.external_attr = 0o100644 << 16
        z.writestr(info, data, compress_type=ZIP_DEFLATED)
digest = hashlib.sha256(archive.read_bytes()).hexdigest()
(out / (archive.name + ".sha256")).write_text(f"{digest}  {archive.name}\n", encoding="ascii")
print(f"{digest}  {archive.name}")
