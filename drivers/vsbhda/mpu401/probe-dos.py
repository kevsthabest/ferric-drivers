#!/usr/bin/env python3
"""Dispatch a timed MPU request to a real-mode test handler in disposable DOS."""
from pathlib import Path
import runpy
import sys

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, executable, qpi = map(Path, sys.argv[1:])
serial = smoke["run"](base, [(executable, "MPUIRQ.EXE"), (qpi, "QPIEMU.DLL")], [
    "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "HDPMI32I -r > COM1",
    "MPUIRQ /FMPUPM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "MPUIRQ /FMPURM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
], fixtures=[smoke["pair_host"]()], memory_mib=256)
for marker in ("HDPMI32 now resident", "MPUIRQ: PM HDPMI port traps PASS",
               "MPUIRQ: RM QPI timed vector 71h PASS"):
    if marker not in serial:
        raise SystemExit("Missing MPU probe evidence: " + marker)
