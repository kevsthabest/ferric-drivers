#!/usr/bin/env python3
"""Run the guarded single-sector EHCI client in disposable FreeDOS/QEMU."""

import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import time


def run(base, bios, broker, out, medium, status):
    root = Path(__file__).resolve().parent.parent
    log = out / f"ehci-read-{medium}.log"
    with tempfile.TemporaryDirectory(prefix="ehci-sector-") as tmp:
        tmp = Path(tmp)
        image = tmp / "floppy.img"
        shutil.copyfile(base, image)
        batch = tmp / "AUTOEXEC.BAT"
        commands = [
            "@ECHO OFF", "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD EHCSECT.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", "EHCSECT > COM1",
            f"IF ERRORLEVEL {status + 1} GOTO BAD",
            *([f"IF NOT ERRORLEVEL {status} GOTO BAD"] if status else []),
            # Confirm a completed/ambiguous trial cannot be rerun or unload custody.
            "EHCSECT > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
            "JLOAD -u EHCSECT.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ECHO EHCI-READ-PASS > COM1", "GOTO DONE", ":BAD",
            "ECHO EHCI-READ-BAD > COM1", ":DONE", "ECHO EHCI-READ-DONE > COM1", "",
        ]
        batch.write_bytes("\r\n".join(commands).encode("ascii"))
        for source, name in [
            (root / "out/EHCSECT.JLM", "EHCSECT.JLM"),
            (root / "out/EHCSECT.COM", "EHCSECT.COM"),
            (broker, "FRES.JLM"), (batch, "AUTOEXEC.BAT"),
        ]:
            subprocess.run(["mcopy", "-o", "-i", str(image), str(source), "::/" + name], check=True)
        args = [
            "qemu-system-i386", "-machine", "pc", "-cpu", "pentium3", "-accel", "tcg", "-m", "64",
            "-display", "none", "-no-reboot", "-monitor", "none", "-nic", "none",
            "-bios", str(bios), "-serial", f"file:{log}", "-drive",
            f"file={image},format=raw,if=floppy", "-boot", "a", "-device", "usb-ehci,id=ehci",
        ]
        if medium != "absent":
            disk = tmp / "stick.img"
            with disk.open("wb") as f:
                f.truncate(4 * 1024 * 1024)
                if medium == "seeded":
                    f.seek(7 * 512)
                    f.write(bytes(((i * 17 + 3) ^ (i >> 3)) & 255 for i in range(512)))
            args += [
                "-drive", f"file={disk},format=raw,if=none,readonly=on,id=stick",
                "-device", "usb-storage,bus=ehci.0,port=1,drive=stick",
            ]
        log.unlink(missing_ok=True)
        serial = ""
        with (out / f"ehci-read-{medium}-stderr.txt").open("wb") as stderr:
            proc = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=stderr)
            try:
                deadline = time.monotonic() + 70
                while time.monotonic() < deadline:
                    if log.exists():
                        serial = log.read_text(errors="replace")
                    if "EHCI-READ-DONE" in serial or proc.poll() is not None:
                        break
                    time.sleep(.2)
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=4)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
        print(f"--- {medium} ---\n{serial}", flush=True)
        statuses = [line for line in serial.splitlines() if line.startswith("EHCSECT: status=")]
        good = "EHCSECT: status=0 sector=7 bytes=512 verified"
        expected = [good if status == 0 else f"EHCSECT: status={status}", "EHCSECT: status=7"]
        if statuses != expected or "EHCI-READ-DONE" not in serial or "EHCI-READ-PASS" not in serial:
            raise SystemExit(f"EHCI {medium}: failed, observed {statuses!r}")
        print(f"EHCI {medium}: PASS", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("bios", type=Path)
    parser.add_argument("broker", type=Path)
    parser.add_argument("--out", type=Path, default=Path("out/ehci-read-qemu"))
    opts = parser.parse_args()
    opts.out.mkdir(parents=True, exist_ok=True)
    for media, status in [("seeded", 0), ("blank", 8), ("absent", 7)]:
        run(opts.base.resolve(), opts.bios.resolve(), opts.broker.resolve(), opts.out.resolve(), media, status)
