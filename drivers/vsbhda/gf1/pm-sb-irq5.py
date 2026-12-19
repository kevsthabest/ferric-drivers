#!/usr/bin/env python3
"""Compare protected-mode SB IRQ delivery on stock and GUS PIO in FreeDOS."""
from array import array
from math import cos, pi, sin
from pathlib import Path
import hashlib
import io
import runpy
import subprocess
import sys
import tempfile
import types
import wave
import zipfile

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, drop, qpi, client = map(Path, sys.argv[1:])
raw = subprocess.check_output([
    "curl", "--proto", "=https", "-fsSL", "--max-time", "45",
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip",
])
with zipfile.ZipFile(io.BytesIO(raw)) as archive:
    host = archive.read("BIN/HDPMI32i.EXE")
assert hashlib.sha256(host).hexdigest() == "5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058"

def verify_dma_tone(path, refill):
    with wave.open(str(path), "rb") as wav:
        assert wav.getnchannels() == 2 and wav.getsampwidth() == 2
        rate = wav.getframerate()
        pcm = array("h", wav.readframes(wav.getnframes()))
    if sys.byteorder != "little":
        pcm.byteswap()
    left = pcm[::2]
    n = 4096
    periods = (32, 48, 64) if refill else (32,)
    refs = []
    for period in periods:
        phase = 2 * pi * (22050 / period) / rate
        refs.append([(cos(phase * i), sin(phase * i)) for i in range(n)])
    found = []
    for start in range(0, len(left) - n + 1, n):
        block = left[start:start+n]
        avg = sum(block) / n
        centered = [sample - avg for sample in block]
        energy = sum(x*x for x in centered)
        if energy / n <= 250**2:
            continue
        scores = []
        for ref in refs:
            a = sum(x*c for x, (c, _) in zip(centered, ref))
            b = sum(x*s for x, (_, s) in zip(centered, ref))
            scores.append(2 * (a*a + b*b) / (n * energy))
        best = max(range(len(refs)), key=scores.__getitem__)
        if scores[best] > 0.22:
            found.append(periods[best])
    if refill:
        remaining = iter(found)
        assert all(any(block == period for block in remaining)
                   for period in (32, 32, 48, 48, 64, 64)), (
            f"ordered DMA refill tones missing: {found}")
        print(f"PMIRQ5: DMA refill tones PASS ({found})", flush=True)
    else:
        assert len(found) >= 2, f"DMA tone missing: {len(found)} matching WAV blocks"
        print(f"PMIRQ5: DMA tone PASS ({len(found)} matching WAV blocks)", flush=True)



def verify_gf1(path, audible):
    with wave.open(str(path), "rb") as wav:
        assert wav.getnchannels() == 2 and wav.getsampwidth() == 2
        rate = wav.getframerate()
        pcm = array("h", wav.readframes(wav.getnframes()))
    if sys.byteorder != "little":
        pcm.byteswap()
    assert len(pcm) >= rate * 2, "GF1 capture did not cover a full second"
    left = pcm[::2]
    n = 4096
    # 96 sample period at the calibrated GF1 rate (~48 kHz).
    ref = [(cos(2 * pi * 500 * i / rate), sin(2 * pi * 500 * i / rate))
           for i in range(n)]
    tone = []
    silent = []
    for start in range(0, len(left) - n + 1, n):
        block = left[start:start+n]
        mean = sum(block) / n
        centered = [v - mean for v in block]
        power = sum(v*v for v in centered)
        if power / n < 160**2:
            silent.append(start)
        else:
            a = sum(v*c for v, (c, _) in zip(centered, ref))
            b = sum(v*s for v, (_, s) in zip(centered, ref))
            if 2*(a*a+b*b)/(n*power) > .25:
                tone.append(start)
    if audible:
        assert len(tone) >= 3, f"protected GF1 tone missing ({len(tone)} blocks)"
        assert sum(x > tone[-1] for x in silent) >= 3, "voice did not stop cleanly"
    else:
        assert max(abs(v) for v in pcm) < 160, "muted GF1 control produced audio"
    print(f"PMGF1: captured 500Hz blocks={len(tone)} muted={not audible}", flush=True)


def lane(driver, mode, probe, opl):
    with tempfile.TemporaryDirectory(prefix="pm-irq5-") as tmp:
        wav = Path(tmp) / "capture.wav"

        def launch(command, *args, **kwargs):
            assert command[0] == "qemu-system-i386"
            command = list(command)
            command[command.index("-m") + 1] = "256"
            return subprocess.Popen(command + [
                "-audiodev", f"wav,id=pmirq,path={wav}",
                "-device", "AC97,audiodev=pmirq",
            ], *args, **kwargs)

        original = smoke["run"]
        wrapper = types.FunctionType(original.__code__, {
            **original.__globals__, "subprocess": types.SimpleNamespace(
                Popen=launch, run=subprocess.run, DEVNULL=subprocess.DEVNULL,
                TimeoutExpired=subprocess.TimeoutExpired),
        }, argdefs=original.__defaults__)
        serial = wrapper(base, [
            (drop / driver, "VSBDOS.EXE"), (qpi, "QPIEMU.DLL"),
            (client, "PMIRQ5.EXE"), (drop / "ICHIRQ.DRV", "ICH.DRV"),
        ], [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1",
            "SET BLASTER=A220 I5 D1 H5 T6",
            f"VSBDOS{mode} /I5 /D1 /H5 /T6 /P0 /OPL{opl} /F48000 /B2 /PS2048 > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            *(["PMIRQ5 gf1 > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
              if probe == "gf1auto" else []),
            "PMIRQ5" + (f" {probe}" if probe != "f2" else "") + " > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            *(["PMIRQ5 refill > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
              if probe == "gf1auto" else []),
            "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
            ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
        ], fixtures=[("HDPMI32I.EXE", host)])
        assert "HDPMI32 now resident" in serial
        if mode:
            assert "resident shared-DMA mixer armed" in serial
        if mode.strip() == "/FGUSPIO" and opl:
            assert any(line.startswith("GUS TRAPS: compact PM DMA/PIC (RM=") and
                       line.endswith(" PM=8)") for line in serial.splitlines()), serial
        expected = {"quiet": "PMIRQ5: quiet PASS", "f2": "PMIRQ5: forced IRQ5 PASS",
                    "dma": "PMIRQ5: DMA IRQ5 PASS",
                    "refill": "PMIRQ5: DMA refill IRQ5 PASS",
                    "gf1": "PMGF1: protected PIO voice 31 PASS",
                    "gf1mute": "PMGF1: protected PIO muted control PASS",
                    "gf1dma": "PMGF1DMA: bounded upload PASS; protected IRQ7 unarmed",
                    "gf1irq": "PMGF1DMA: cooperative protected IRQ7 PASS",
                    "gf1auto": "PMGF1DMA: ordinary protected DMA and IRQ7 PASS"}[probe]
        assert serial.count(expected) == 1
        if probe == "gf1auto":
            assert serial.count("PMIRQ5: DMA refill IRQ5 PASS") == 1, serial
            assert serial.count("PMGF1: protected PIO voice 31 PASS") == 1, serial
            verify_gf1(wav, audible=True)
        if probe in ("dma", "refill", "gf1auto"):
            verify_dma_tone(wav, refill=probe != "dma")
        if probe in ("gf1", "gf1mute"):
            verify_gf1(wav, audible=probe == "gf1")
        print(f"{driver}{mode} opl={opl}: {expected}", flush=True)

failures = []
for driver, mode in (("VSBHDA.EXE", ""), ("GUSPROBE.EXE", " /FGUSPIO")):
    # Keep the unmodified reference on its working default. Stock /OPL0
    # clears bitmap bits but keeps the OPL callbacks in its dense table.
    for opl in ((0, 1) if mode else (1,)):
        for probe in ("quiet", "f2", "dma", "refill"):
            try:
                lane(driver, mode, probe, opl)
            except (SystemExit, AssertionError) as exc:
                failures.append(f"{driver}{mode} opl={opl} probe={probe}: {exc}")
for probe in ("gf1", "gf1mute"):
    try:
        lane("GUSPROBE.EXE", " /FGUSPIO", probe, 1)
    except (SystemExit, AssertionError) as exc:
        failures.append(f"protected GF1 {probe}: {exc}")
for probe in ("gf1dma", "gf1irq", "gf1auto"):
    try:
        lane("GUSPROBE.EXE", " /FGUSPM7" if probe == "gf1auto" else " /FGUSSB", probe, 1)
    except (SystemExit, AssertionError) as exc:
        failures.append(f"protected GF1 DMA3 {probe}: {exc}")
if failures:
    raise SystemExit("\n".join(failures))
