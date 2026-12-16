#!/usr/bin/env python3
"""Dispatch a timed MPU request to a real-mode test handler in disposable DOS."""
from pathlib import Path
import runpy
import sys

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, executable, qpi = map(Path, sys.argv[1:])
host = smoke["pair_host"]()
failed = []
for mode, marker in [("PM", "MPUIRQ: PM HDPMI port traps PASS"),
                     ("RM", "MPUIRQ: RM QPI timed vector 71h PASS"),
                     ("ASYNC", "MPUIRQ: RM active timer vector 71h PASS")]:
    # Isolate both legs so a trap fault or incomplete teardown in one
    # run does not suppress evidence from the other.
    try:
        serial = smoke["run"](base, [(executable, "MPUIRQ.EXE"), (qpi, "QPIEMU.DLL")], [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1",
            f"MPUIRQ /FMPU{mode} > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
            ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
        ], fixtures=[host], memory_mib=256)
        if "HDPMI32 now resident" not in serial or marker not in serial:
            failed.append(mode + " (missing PASS marker)")
    except SystemExit:
        failed.append(mode)
if failed:
    raise SystemExit("MPU rehearsal failed: " + ", ".join(failed))

# Different PSP, after the VSBHDA test fixture has returned to COMMAND.COM.
# Deliberately leave the resident fixture in place until this VM is discarded.
serial = smoke["run"](base, [(executable, "MPUIRQ.EXE"), (qpi, "QPIEMU.DLL"),
                            (executable.with_name("MPUGUEST.COM"), "MPUGUEST.COM")], [
    "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "HDPMI32I -r > COM1",
    # HDPMI may set a nonzero shell error level on a successful TSR.
    # Require both the install marker and the independent guest result.
    "MPUIRQ /FMPURESID > COM1",
    "MPUGUEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
], fixtures=[host], memory_mib=256)
for marker in ("HDPMI32 now resident", "MPUIRQ: resident V86 test installed",
               "MPUGUEST: separate DOS program received timed IRQ9 PASS"):
    if marker not in serial:
        raise SystemExit("Missing resident MPU probe evidence: " + marker)
