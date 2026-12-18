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

def verify_dma_tone(path):
    with wave.open(str(path), "rb") as wav:
        assert wav.getnchannels() == 2 and wav.getsampwidth() == 2
        rate = wav.getframerate()
        pcm = array("h", wav.readframes(wav.getnframes()))
    if sys.byteorder != "little":
        pcm.byteswap()
    left = pcm[::2]
    n = 4096
    phase = 2 * pi * (22050 / 32) / rate
    ref = [(cos(phase * i), sin(phase * i)) for i in range(n)]
    hits = 0
    for start in range(0, len(left) - n + 1, n):
        block = left[start:start+n]
        avg = sum(block) / n
        a = b = energy = 0
        for sample, (c, s) in zip(block, ref):
            x = sample - avg
            a += x * c
            b += x * s
            energy += x * x
        hits += energy / n > 250**2 and 2 * (a*a + b*b) / (n * energy) > 0.22
    assert hits >= 2, f"DMA tone missing: {hits} matching WAV blocks"
    print(f"PMIRQ5: DMA tone PASS ({hits} matching WAV blocks)", flush=True)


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
            "PMIRQ5" + (f" {probe}" if probe != "f2" else "") + " > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
            ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
        ], fixtures=[("HDPMI32I.EXE", host)])
        assert "HDPMI32 now resident" in serial
        if mode:
            assert "resident shared-DMA mixer armed" in serial
        if mode and opl:
            assert any(line.startswith("GUS TRAPS: compact PM DMA/PIC (RM=") and
                       line.endswith(" PM=8)") for line in serial.splitlines()), serial
        expected = {"quiet": "PMIRQ5: quiet PASS", "f2": "PMIRQ5: forced IRQ5 PASS",
                    "dma": "PMIRQ5: DMA IRQ5 PASS"}[probe]
        assert serial.count(expected) == 1
        if probe == "dma":
            verify_dma_tone(wav)
        print(f"{driver}{mode} opl={opl}: {expected}", flush=True)

failures = []
for driver, mode in (("VSBHDA.EXE", ""), ("GUSPROBE.EXE", " /FGUSPIO")):
    # Keep the unmodified reference on its working default. Stock /OPL0
    # clears bitmap bits but keeps the OPL callbacks in its dense table.
    for opl in ((0, 1) if mode else (1,)):
        for probe in ("quiet", "f2", "dma"):
            try:
                lane(driver, mode, probe, opl)
            except (SystemExit, AssertionError) as exc:
                failures.append(f"{driver}{mode} opl={opl} probe={probe}: {exc}")
if failures:
    raise SystemExit("\n".join(failures))
