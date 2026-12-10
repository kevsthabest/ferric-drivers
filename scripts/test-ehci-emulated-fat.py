#!/usr/bin/env python3
"""Run the read-only EHCI DOS drive mount in disposable FreeDOS/QEMU."""

import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile
import time


def run(base, bios, broker, out, medium):
    root = Path(__file__).resolve().parent.parent
    log = out / f"ehci-fat-{medium}.log"
    with tempfile.TemporaryDirectory(prefix="ehci-fat-") as tmp:
        tmp = Path(tmp)
        image = tmp / "floppy.img"
        shutil.copyfile(base, image)
        def copy_in(source, name):
            subprocess.run(["mcopy", "-o", "-i", str(image), str(source), "::/" + name], check=True)

        config = tmp / "CONFIG.SYS"
        subprocess.run(["mcopy", "-i", str(image), "::/CONFIG.SYS", str(config)], check=True)
        config.write_bytes(config.read_bytes() + b"\r\nDEVICE=USBRO.SYS\r\n")
        copy_in(config, "CONFIG.SYS")
        status = 0 if medium == "fat12" else 7
        marker = "FERRIC-DOS-EHCI-FAT12-FILE-READ"
        if status == 0:
            proof = tmp / "ROCHECK.COM"
            subprocess.run(["nasm", "-f", "bin", "-o", str(proof),
                            str(root / "scripts/ehci-fat-write-refusal.asm")], check=True)
            copy_in(proof, proof.name)
        batch = tmp / "AUTOEXEC.BAT"
        commands = [
            "@ECHO OFF", "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD EHCFAT.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", "EHCFAT > COM1",
            f"IF ERRORLEVEL {status + 1} GOTO BAD",
            *([f"IF NOT ERRORLEVEL {status} GOTO BAD"] if status else []),
            *(["DIR C:\\ > COM1", "IF ERRORLEVEL 1 GOTO BAD",
               "TYPE C:\\HELLO.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
               "ROCHECK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
               "TYPE C:\\HELLO.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
               if status == 0 else []),
            # Confirm a completed/ambiguous trial cannot be rerun or unload custody.
            "EHCFAT > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
            "JLOAD -u EHCFAT.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ECHO EHCI-FAT-PASS > COM1", "GOTO DONE", ":BAD",
            "ECHO EHCI-FAT-BAD > COM1", ":DONE", "ECHO EHCI-FAT-DONE > COM1", "",
        ]
        batch.write_bytes("\r\n".join(commands).encode("ascii"))
        for source, name in [
            (root / "out/EHCFAT.JLM", "EHCFAT.JLM"),
            (root / "out/EHCFAT.COM", "EHCFAT.COM"),
            (root / "out/USBRO.SYS", "USBRO.SYS"),
            (broker, "FRES.JLM"), (batch, "AUTOEXEC.BAT"),
        ]:
            copy_in(source, name)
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
            if medium == "fat12":
                subprocess.run(["mkfs.fat", "-F", "12", "-n", "USBEHCIFAT", str(disk)], check=True)
                payload = tmp / "HELLO.TXT"
                payload.write_bytes((marker + "\r\n").encode("ascii"))
                subprocess.run(["mcopy", "-i", str(disk), str(payload), "::/HELLO.TXT"], check=True)
            disk_sha = hashlib.sha256(disk.read_bytes()).digest()
            args += [
                "-drive", f"file={disk},format=raw,if=none,readonly=on,id=stick",
                "-device", "usb-storage,bus=ehci.0,port=1,drive=stick",
            ]
        log.unlink(missing_ok=True)
        serial = ""
        with (out / f"ehci-fat-{medium}-stderr.txt").open("wb") as stderr:
            proc = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=stderr)
            try:
                deadline = time.monotonic() + 70
                while time.monotonic() < deadline:
                    if log.exists():
                        serial = log.read_text(errors="replace")
                    if "EHCI-FAT-DONE" in serial or proc.poll() is not None:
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
        if medium != "absent" and hashlib.sha256(disk.read_bytes()).digest() != disk_sha:
            raise SystemExit("EHCI medium unexpectedly changed")
        print(f"--- {medium} ---\n{serial}", flush=True)
        statuses = [line for line in serial.splitlines() if line.startswith("EHCFAT: status=")]
        expected = [f"EHCFAT: status={status}", "EHCFAT: status=7"]
        if statuses != expected or "EHCI-FAT-DONE" not in serial or "EHCI-FAT-PASS" not in serial:
            raise SystemExit(f"EHCI {medium}: failed, observed {statuses!r}")
        if status == 0 and ("USBEHCIFAT" not in serial or serial.splitlines().count(marker) != 2
                            or "Directory of C:" not in serial or "DOS-C-WRITE-PROTECTED" not in serial):
            raise SystemExit("EHCI FAT12 drive listing or repeated file contents missing")
        if status != 0 and marker in serial:
            raise SystemExit("EHCI refused medium unexpectedly served the file")
        print(f"EHCI {medium}: PASS", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("bios", type=Path)
    parser.add_argument("broker", type=Path)
    parser.add_argument("--out", type=Path, default=Path("out/ehci-fat-qemu"))
    opts = parser.parse_args()
    opts.out.mkdir(parents=True, exist_ok=True)
    for media in ("fat12", "blank", "absent"):
        run(opts.base.resolve(), opts.bios.resolve(), opts.broker.resolve(), opts.out.resolve(), media)
