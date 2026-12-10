#!/usr/bin/env python3
"""Read-only ALIAUD V86 smoke in an isolated FreeDOS/Jemm floppy."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
COMMANDS = [
    "ALIINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    "JLOAD ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ALIINFO > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
    "ALIINFO /P > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
    "ALIINFO /S > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
    "JLOAD -u ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ALIINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "JLOAD ALIAUD.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
    "ALIINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO END",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":END", "ECHO ALIAUD-SMOKE-DONE > COM1",
]


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: qemu-smoke.py <FreeDOS/Jemm boot floppy> <FERRIC.JLM fixture>")
    base, integrated = (Path(a).resolve(strict=True) for a in sys.argv[1:])
    with tempfile.TemporaryDirectory(prefix="aliaud-qemu-") as temp:
        temp = Path(temp)
        image, log, batch = (temp / name for name in ("audio.img", "qemu.log", "AUTOEXEC.BAT"))
        shutil.copyfile(base, image)
        batch.write_bytes(("\r\n".join(["@ECHO OFF", *COMMANDS, ""])).encode("ascii"))
        shutil.copyfile(integrated, temp / "FERRIC.JLM")
        files = [batch, ROOT / "out/ALIAUD.JLM", ROOT / "out/ALIINFO.COM", temp / "FERRIC.JLM"]
        subprocess.run(["mcopy", "-o", "-i", str(image), *map(str, files), "::/"], check=True)
        proc = subprocess.Popen([
            "qemu-system-i386", "-machine", "pc", "-cpu", "pentium3", "-accel", "tcg",
            "-m", "64", "-display", "none", "-no-reboot", "-monitor", "none", "-nic", "none",
            "-drive", f"file={image},format=raw,if=floppy", "-boot", "a",
            "-serial", f"file:{log}",
        ], stdin=subprocess.DEVNULL)
        serial = ""
        try:
            deadline = time.monotonic() + 70
            while time.monotonic() < deadline:
                if log.exists():
                    serial = log.read_text(errors="replace")
                if "ALIAUD-SMOKE-DONE" in serial or proc.poll() is not None:
                    break
                time.sleep(0.2)
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
        print(serial)
        statuses = [line.strip() for line in serial.splitlines() if line.startswith("ALIINFO:")]
        expected = ["ALIINFO: status=" + str(code) for code in (9, 1, 4, 4, 9, 9)]
        if (statuses != expected or "ALIAUD-SMOKE-PASS" not in serial
                or "ALIAUD-SMOKE-DONE" not in serial or "ALIAUD-SMOKE-FAIL" in serial):
            raise SystemExit("ALIAUD smoke failed")


if __name__ == "__main__":
    main()
