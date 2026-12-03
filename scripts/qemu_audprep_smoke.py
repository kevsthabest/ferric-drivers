#!/usr/bin/env python3
"""Boot a scratch FreeDOS 1.4 floppy and exercise both VSBHDA setup paths."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import zipfile

END = "AUD_SMOKE_DONE"


def main():
    args = argparse.ArgumentParser(description=__doc__)
    for key in ("boot-floppy", "jemm-zip", "hdpmi", "bundle"):
        args.add_argument("--" + key, required=True, type=Path)
    args.add_argument("--qemu", default="qemu-system-i386")
    args.add_argument("--mcopy", default="mcopy")
    opt = args.parse_args()

    def boot(work, batch):
        image = work / "test.img"
        shutil.copyfile(opt.boot_floppy, image)
        copy = [opt.mcopy, "-o", "-i", str(image)]
        subprocess.run([*copy, "::/FREEDOS/BIN/COMMAND.COM",
                        str(work / "COMMAND.COM")], check=True)
        with zipfile.ZipFile(opt.jemm_zip) as zf:
            for name in ("JEMMEX.EXE", "JLOAD.EXE"):
                (work / name).write_bytes(zf.read(name))
        shutil.copyfile(opt.hdpmi, work / "HDPMI32I.EXE")
        config = ["DEVICE=JEMMEX.EXE NOEMS D=64", "DOS=HIGH,UMB",
                  r"SHELL=COMMAND.COM /P=A:\AUTOEXEC.BAT /E:512 /F"]
        for name, lines in (("FDCONFIG.SYS", config),
                            ("AUTOEXEC.BAT", ["@ECHO OFF", *batch, f"ECHO {END} > COM1"])):
            (work / name).write_bytes(("\r\n".join(lines) + "\r\n").encode("ascii"))
        source = Path(__file__).resolve().parents[1] / "tests/vsbhda/audtest.asm"
        subprocess.run(["nasm", "-f", "bin", "-o", str(work / "AUDTEST.COM"),
                        str(source)], check=True)
        boot_files = ("JEMMEX.EXE", "JLOAD.EXE", "COMMAND.COM", "HDPMI32I.EXE",
                      "FDCONFIG.SYS", "AUTOEXEC.BAT", "AUDTEST.COM")
        bundle_files = ("VSBHDA.EXE", "ALI5451.DRV", "AUDPREP.JLM", "FERRIC.JLM", "QPIEMU.DLL")
        subprocess.run([*copy, *(str(work / b) for b in boot_files),
                        *(str(opt.bundle / b) for b in bundle_files), "::"], check=True)
        log = work / "serial.log"
        log.unlink(missing_ok=True)
        with subprocess.Popen([opt.qemu, "-cpu", "pentium3", "-machine", "pc",
                               "-m", "64", "-accel", "tcg", "-display", "none",
                               "-monitor", "none", "-nic", "none", "-snapshot",
                               "-drive", f"file={image},format=raw,if=floppy",
                               "-serial", f"file:{log}"], stdout=subprocess.DEVNULL) as proc:
            try:
                deadline = time.monotonic() + 20
                while time.monotonic() < deadline and proc.poll() is None:
                    if log.exists():
                        trace = [line.strip() for line in log.read_text(errors="replace").splitlines()]
                        if trace and trace[-1] == END:
                            return trace
                    time.sleep(0.1)
                raise RuntimeError("guest did not finish: " + (log.read_text(errors="replace") if log.exists() else "no serial output"))
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()

    with tempfile.TemporaryDirectory(prefix="audprep-qemu-") as td:
        work = Path(td)
        for provider, other in (("AUDPREP", "FERRIC"), ("FERRIC", "AUDPREP")):
            standalone = provider == "AUDPREP"
            rows = boot(work, [
                f"JLOAD {provider}.JLM > COM1", f"JLOAD {other}.JLM > COM1",
                *(["AUDTEST > COM1"] if standalone else []),
                "JLOAD QPIEMU.DLL > COM1", "LH HDPMI32I.EXE -r", "SET BLASTER=A220 I5 D1 T4",
                "VSBHDA /DF:ALI5451.DRV /B2 /PS1024 /OPL1 > COM1",
                f"JLOAD -u {provider}.JLM > COM1",
            ])
            expected = [
                f"JLoad: '{provider}.JLM' loaded successfully.",
                f"JLoad: '{other}.JLM' failed to load.",
                *(["AUDTEST: ping, no hardware and status buffer checks passed"] if standalone else []),
                "JLoad: 'QPIEMU.DLL' loaded successfully.",
                f"ALI5451: preparing via {provider}.JLM",
                "ALI5451: prepare failed AX=1",
                f"JLoad: '{provider}.JLM' unloaded successfully.",
            ]
            position = 0
            for row in rows:
                if position < len(expected) and row == expected[position]:
                    position += 1
            if position != len(expected):
                raise RuntimeError(f"expected {expected[position]!r}, got:\n" + "\n".join(rows))
            print(f"PASS: {provider} first, {other} refused, VSBHDA no-device path and unload")


if __name__ == "__main__":
    main()
