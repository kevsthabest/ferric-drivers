#!/usr/bin/env python3
"""Native denial plus real Jemm/FD0B/VDMAD with separate synthetic NEC inputs."""
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parent.parent
run = runpy.run_path(str(root / "scripts/usbhost-probe-qemu.py"))["run"]
out = root / "out"
logs = out / "nec-ehci-qemu"
logs.mkdir(exist_ok=True)
bios = Path(sys.argv[2]).resolve(strict=True)

with tempfile.TemporaryDirectory(prefix="nec-ehci-") as work:
    img = Path(work) / "case.img"
    shutil.copyfile(sys.argv[1], img)
    for name in ["NECCOLD.COM", "NECCOLD.JLM", "FERRIC.JLM", "NECEHCI.COM", "NECEHCI.JLM", "NECETST.JLM", "NECETST.COM", "PREPFRES.JLM"]:
        target = "FRES.JLM" if name == "PREPFRES.JLM" else name
        subprocess.run(["mcopy", "-o", "-i", str(img), str(out / name), "::/" + target], check=True)

    def load(name):
        return [f"JLOAD {name}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD"]

    def unload(name):
        return [f"JLOAD -u {name}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD"]

    def expect(name, status):
        return [f"{name} > COM1", f"IF ERRORLEVEL {status+1} GOTO BAD",
                f"IF NOT ERRORLEVEL {status} GOTO BAD"]

    run(img, logs, "cold-no-broker", [
        *load("NECCOLD"), *expect("NECCOLD", 4), *unload("NECCOLD"),
    ], True, ["NECCOLD: status=4"], bios=bios)
    run(img, logs, "cold-refusal", [
        *load("FRES"), *load("NECCOLD"), *expect("NECEHCI", 5),
        *expect("NECCOLD", 2), *expect("NECCOLD", 2), *unload("NECCOLD"),
        *load("NECEHCI"), *expect("NECCOLD", 5), *unload("NECEHCI"), *unload("FRES"),
    ], True, ["NECEHCI: status=5", "NECCOLD: status=5",
              "JLoad: 'FRES.JLM' unloaded successfully."], bios=bios,
        counts={"NECCOLD: status=2": 2})
    run(img, logs, "nec-no-broker", [
        *load("NECEHCI"), *expect("NECEHCI", 4), *unload("NECEHCI"),
    ], True, ["NECEHCI: status=4"], bios=bios)
    run(img, logs, "nec-core-present", [
        *load("FERRIC"), "JLOAD NECEHCI.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
    ], True, ["JLoad: 'NECEHCI.JLM' failed to load."], bios=bios)
    run(img, logs, "nec-group", [
        *load("FRES"), *load("NECEHCI"),
        *expect("NECETST", 5), *expect("NECEHCI", 2), *expect("NECEHCI", 2),
        *unload("NECEHCI"), *load("NECETST"), *expect("NECEHCI", 5),
        *expect("NECETST", 0), *expect("NECETST", 0), *unload("NECETST"), *unload("FRES"),
    ], True, ["NECETST: status=5", "NECEHCI: status=5",
              "JLoad: 'FRES.JLM' unloaded successfully."], bios=bios,
        counts={"NECEHCI: status=2": 2, "NECETST: status=0": 2})
