#!/usr/bin/env python3
"""Exercise the real FD07/VDMAD adapter in a disposable FreeDOS/Jemm guest."""

import argparse
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path, help="pinned FreeDOS/Jemm base floppy image")
    parser.add_argument("bios", type=Path, help="idle SeaBIOS fixture built without USB init")
    parser.add_argument("broker", type=Path, help="pinned FD07 FRES.JLM")
    parser.add_argument("--retain", action="store_true", help="test an injected page-free refusal")
    parser.add_argument("--integrated", type=Path, help="existing FERRIC.JLM for the coexistence refusal")
    parser.add_argument("--out", type=Path, default=Path("out/ehci-prepare-qemu"))
    opts = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    run = runpy.run_path(str(root / "scripts/usbhost-probe-qemu.py"))["run"]
    opts.out.mkdir(parents=True, exist_ok=True)
    base = opts.base.resolve(strict=True)
    bios = opts.bios.resolve(strict=True)

    with tempfile.TemporaryDirectory(prefix="ehcprep-") as work:
        image = Path(work) / "base.img"
        shutil.copyfile(base, image)

        def copy(source: Path, dos_name: str):
            subprocess.run(
                ["mcopy", "-o", "-i", str(image), str(source.resolve(strict=True)), "::/" + dos_name],
                check=True,
            )

        copy(root / "out/EHCPREP.JLM", "EHCPREP.JLM")
        copy(root / "out/EHCPREP.COM", "EHCPREP.COM")
        copy(opts.broker, "FRES.JLM")
        load = ["JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD EHCPREP.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
        unload = ["JLOAD -u EHCPREP.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                  "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD"]

        run(image, opts.out, "idle-ehci-prepare", [
            *load, "EHCPREP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "EHCPREP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            *unload,
        ], True, ["JLoad: 'EHCPREP.JLM' unloaded successfully.",
                  "JLoad: 'FRES.JLM' unloaded successfully."],
            bios=bios, counts={"EHCPREP: status=0": 2})
        run(image, opts.out, "no-ehci-refusal", [
            *load, "EHCPREP > COM1", "IF ERRORLEVEL 4 GOTO BAD",
            "IF NOT ERRORLEVEL 3 GOTO BAD", *unload,
        ], False, ["EHCPREP: status=3"], bios=bios)
        run(image, opts.out, "missing-broker-refusal", [
            "JLOAD EHCPREP.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "EHCPREP > COM1", "IF ERRORLEVEL 5 GOTO BAD",
            "IF NOT ERRORLEVEL 4 GOTO BAD", *unload[:2],
        ], True, ["EHCPREP: status=4"], bios=bios)
        if opts.retain:
            copy(root / "out/EHCHOLD.JLM", "EHCHOLD.JLM")
            run(image, opts.out, "unmap-retains-custody", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD EHCHOLD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "EHCPREP > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
                "EHCPREP > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
                "JLOAD -u EHCHOLD.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u FRES.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            ], True, ["JLoad: 'EHCHOLD.JLM' failed to unload.",
                      "JLoad: 'FRES.JLM' failed to unload."],
                bios=bios, counts={"EHCPREP: status=7": 2})
        if opts.integrated is not None:
            copy(opts.integrated, "FERRIC.JLM")
            run(image, opts.out, "integrated-owner-refusal", [
                "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD EHCPREP.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                "EHCPREP > COM1", "IF ERRORLEVEL 10 GOTO BAD",
                "IF NOT ERRORLEVEL 9 GOTO BAD",
            ], True, ["EHCPREP: status=9"], bios=bios)


if __name__ == "__main__":
    main()
