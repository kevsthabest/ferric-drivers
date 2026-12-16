#!/usr/bin/env python3
"""Prove VSBHDA's real SB DMA/IRQ and timer delivery with an emulated AC97 backend."""
from array import array
from math import cos, sin, pi
from pathlib import Path
import runpy
import sys
import tempfile
import wave

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, executable, qpi = map(Path, sys.argv[1:])


def verify_wave(path):
    with wave.open(str(path), "rb") as wav:
        assert wav.getsampwidth() == 2 and wav.getnchannels() == 2, "expected signed 16-bit stereo"
        rate = wav.getframerate()
        data = array("h", wav.readframes(wav.getnframes()))
    if sys.byteorder != "little":
        data.byteswap()
    left = data[::2]
    tone = 22050 / 32
    n = 4096
    ref = [(cos(2*pi*tone*i/rate), sin(2*pi*tone*i/rate)) for i in range(n)]
    # A square wave has harmonics. Require strong energy at the intended
    # fundamental in two non-overlapping windows, not just mixer noise.
    hits = 0
    for start in range(0, len(left)-n+1, n):
        span = left[start:start+n]
        avg = sum(span)/n
        a = b = energy = 0
        for sample, (c, s) in zip(span, ref):
            v = sample-avg
            energy += v*v
            a += v*c
            b += v*s
        if energy/n > 250**2 and 2*(a*a+b*b)/(n*energy) > 0.25:
            hits += 1
    if hits < 2:
        raise SystemExit("MPUSB: missing expected 689 Hz SB tone in backend capture")
    print(f"MPUSB: backend WAV PASS tone={tone:.2f}Hz blocks={hits}", flush=True)


def run_voice(control):
    name = "SB16-only" if control else "SB16+MPU"
    with tempfile.TemporaryDirectory(prefix="mpusb-wav-") as tmp:
        wav = Path(tmp) / "SB.WAV"
        driver = executable.with_name("VSBHDA.EXE") if control else executable
        mode = "" if control else " /FMPUSB"
        guest = " /C" if control else ""
        serial = smoke["run"](base,
            [(driver, "VSBDOS.EXE"), (qpi, "QPIEMU.DLL"),
             (executable.with_name("MPUSB.COM"), "MPUSB.COM"),
             (executable.with_name("ICH.DRV"), "ICH.DRV")], [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1",
            "SET BLASTER=A220 I5 D1 H5 T6",
            f"VSBDOS{mode} /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
            f"MPUSB.COM{guest} > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            *([] if control else [
                "ECHO MPUSB: launching second independent client > COM1",
                "MPUSB.COM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ]),
            "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
            ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
        ], fixtures=[smoke["pair_host"]()], memory_mib=256,
           extra_qemu=["-audiodev", f"wav,id=mpusink,path={wav}",
                       "-device", "AC97,audiodev=mpusink"])
        markers = ("MPUSB: SB16-only DMA and IRQ5 PASS",) if control else (
            "MPUSB: shared SB16/MPU fixture armed",
            "MPUSB: timed IRQ9 during SB16 DMA, followed by IRQ5 PASS",
        )
        for marker in markers:
            if marker not in serial:
                raise SystemExit("Missing " + name + " result: " + marker)
        if not control:
            first, sep, second = serial.partition("MPUSB: launching second independent client")
            marker = markers[-1]
            if not sep or first.count(marker) != 1 or second.count(marker) != 1:
                raise SystemExit("MPUSB: expected fresh IRQ9 and IRQ5 in both clients")
        verify_wave(wav)
        print(f"MPUSB: {name} control and WAV PASS", flush=True)


errors = []
for control in (True, False):
    try:
        run_voice(control)
    except (SystemExit, OSError, AssertionError, wave.Error) as exc:
        errors.append(f"{'SB16-only' if control else 'SB16+MPU'}: {exc}")
if errors:
    raise SystemExit("MPUSB: " + "; ".join(errors))
