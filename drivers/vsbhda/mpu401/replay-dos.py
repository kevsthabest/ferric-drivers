#!/usr/bin/env python3
"""Run the DOS transcript replay in an isolated copy of the pinned floppy."""
import runpy
import sys
from pathlib import Path

success = "MPU401: handshake, routing, timing and FIFO tests PASS"
root = Path(__file__).resolve().parents[3]
run = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))["run"]
base, replay = map(Path, sys.argv[1:])
serial = run(base, [(replay, "MPUREPLY.EXE")], [
    "MPUREPLY.EXE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
])
if success not in serial:
    raise SystemExit("MPU401 transcript replay did not print its PASS marker")
