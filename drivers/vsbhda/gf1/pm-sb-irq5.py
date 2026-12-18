#!/usr/bin/env python3
"""Compare protected-mode SB IRQ delivery on stock and GUS PIO in FreeDOS."""
from pathlib import Path
import hashlib
import io
import runpy
import subprocess
import sys
import tempfile
import types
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

def lane(driver, mode, quiet, opl):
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
            "PMIRQ5" + (" quiet" if quiet else "") + " > COM1",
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
        expected = "PMIRQ5: quiet PASS" if quiet else "PMIRQ5: forced IRQ5 PASS"
        assert serial.count(expected) == 1
        print(f"{driver}{mode} opl={opl}: {expected}", flush=True)

failures = []
for driver, mode in (("VSBHDA.EXE", ""), ("GUSPROBE.EXE", " /FGUSPIO")):
    # Keep the unmodified reference on its working default. Stock /OPL0
    # clears bitmap bits but keeps the OPL callbacks in its dense table.
    for opl in ((0, 1) if mode else (1,)):
        for quiet in (True, False):
            try:
                lane(driver, mode, quiet, opl)
            except (SystemExit, AssertionError) as exc:
                failures.append(f"{driver}{mode} opl={opl} quiet={quiet}: {exc}")
if failures:
    raise SystemExit("\n".join(failures))
