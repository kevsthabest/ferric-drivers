"""Run only isolated real- and protected-mode GUS scalar word tests."""
from pathlib import Path
import hashlib
import io
import runpy
import subprocess
import sys
import zipfile

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, program, qpi = map(Path, sys.argv[1:])
archive = subprocess.check_output(["curl", "--proto", "=https", "-fsSL", "--max-time", "45",
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip"])
with zipfile.ZipFile(io.BytesIO(archive)) as z:
    host = z.read("BIN/HDPMI32i.EXE")
if hashlib.sha256(host).hexdigest() != "5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058":
    raise SystemExit("Unexpected HDPMI fixture")
serial = smoke["run"](base, [(program,"GUSPROBE.EXE"), (qpi,"QPIEMU.DLL")], [
    "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "HDPMI32I -r > COM1",
    "GUSPROBE /FGUSPM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FGUSRM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FGUSDMA > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
], fixtures=[("HDPMI32I.EXE",host)])
for marker in ("HDPMI32 now resident", "GUSPROBE: QPI word PASS", "GUSPROBE: HDPMI word PASS", "GUSPROBE: HDPMI DMA3 and V86 IRQ7 through PCM seam PASS"):
    if marker not in serial:
        raise SystemExit("Missing GUS probe evidence: " + marker)
