#!/usr/bin/env python3
"""Run the read-only EHCI DOS drive mount in disposable FreeDOS/QEMU."""

import argparse
import hashlib
import json
import os
import re
import select
from pathlib import Path
import shutil
import subprocess
import tempfile
import time


def qmp_mouse(proc: subprocess.Popen):
    pending = bytearray()
    def message():
        deadline = time.monotonic() + 4
        while b"\n" not in pending:
            remain = max(0, deadline - time.monotonic())
            if not select.select([proc.stdout], [], [], remain)[0]:
                raise TimeoutError("QEMU monitor reply")
            data = os.read(proc.stdout.fileno(), 4096)
            if not data:
                raise EOFError("QEMU monitor closed")
            pending.extend(data)
            if len(pending) > 65536:
                raise RuntimeError("oversized QEMU monitor reply")
        line, _, tail = pending.partition(b"\n")
        pending[:] = tail
        return json.loads(line)
    def command(cmd, args=None):
        request = {"execute": cmd}
        if args is not None:
            request["arguments"] = args
        proc.stdin.write(json.dumps(request).encode("ascii") + b"\n")
        proc.stdin.flush()
        while True:
            reply = message()
            if "return" in reply:
                return reply["return"]
            if "error" in reply:
                raise RuntimeError(reply)
    if "QMP" not in message():
        raise RuntimeError("expected QMP greeting")
    command("qmp_capabilities")
    mice = command("human-monitor-command", {"command-line": "info mice"})
    usb = re.findall(r"(?:^|\n)\s*\*?\s*Mouse #(\d+): *QEMU (?:USB|HID) Mouse", mice, re.I)
    if len(usb) != 1:
        raise RuntimeError(f"expected one emulated USB mouse: {mice!r}")
    command("human-monitor-command", {"command-line": f"mouse_set {usb[0]}"})
    command("input-send-event", {"events": [
        {"type": "rel", "data": {"axis": "x", "value": 13}},
        {"type": "rel", "data": {"axis": "y", "value": -7}},
        {"type": "btn", "data": {"button": "left", "down": True}},
    ]})
    def release():
        command("input-send-event", {"events": [
            {"type": "btn", "data": {"button": "left", "down": False}},
        ]})
    return release

def run(base, bios, broker, out, medium, mouse_dir=None, mouse_first=False, shared=False):
    root = Path(__file__).resolve().parent.parent
    suffix = "mouse-first" if mouse_first else "disk-first"
    name = f"shared-{medium}" if shared else f"mixed-{suffix}" if mouse_dir else medium
    log = out / f"ehci-fat-{name}.log"
    client = "SHRFAT" if shared else "MIXFAT" if mouse_dir else "EHCFAT"
    driver = "USBSHR.SYS" if shared else "USBMIX.SYS" if mouse_dir else "USBRO.SYS"
    with tempfile.TemporaryDirectory(prefix="ehci-fat-") as tmp:
        tmp = Path(tmp)
        image = tmp / "floppy.img"
        shutil.copyfile(base, image)
        def copy_in(source, name):
            subprocess.run(["mcopy", "-o", "-i", str(image), str(source), "::/" + name], check=True)

        config = tmp / "CONFIG.SYS"
        subprocess.run(["mcopy", "-i", str(image), "::/CONFIG.SYS", str(config)], check=True)
        config.write_bytes(config.read_bytes() + f"\r\nDEVICE={driver}\r\n".encode("ascii"))
        copy_in(config, "CONFIG.SYS")
        absent_companion = shared and medium == "no-companion"
        old_owner = shared and medium == "old-owner"
        status = 2 if absent_companion else 0 if medium == "fat12" or old_owner else 7
        marker = "FERRIC-DOS-EHCI-FAT12-FILE-READ"
        if status == 0:
            proof = tmp / "ROCHECK.COM"
            subprocess.run(["nasm", "-f", "bin", "-o", str(proof),
                            str(root / "scripts/ehci-fat-write-refusal.asm")], check=True)
            copy_in(proof, proof.name)
        if mouse_dir:
            for name_in in ("USBEMU.JLM", "USBM33.COM", "M33TEST.COM"):
                copy_in(mouse_dir / name_in, name_in)
        start_mouse = ["JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                       "USBM33 > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if mouse_dir else []
        if shared and status == 0:
            for source, staged in (("SHRM33.COM", "SHRM33.COM"),
                                   ("SHRTEST.COM", "M33TEST.COM"),
                                   ("SHROLD.COM", "M33OLD.COM")):
                copy_in(root / "out" / source, staged)
            if old_owner:
                mouse_motion = ["M33OLD > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                                "SHRM33 > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
                                "M33OLD CHECK > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
            else:
                mouse_motion = ["SHRM33 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                                "M33TEST > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
        else:
            mouse_motion = ["M33TEST > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if mouse_dir else []
        batch = tmp / "AUTOEXEC.BAT"
        commands = [
            "@ECHO OFF", "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            *(start_mouse if mouse_first else []),
            f"JLOAD {client}.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", f"{client} > COM1",
            f"IF ERRORLEVEL {status + 1} GOTO BAD",
            *([f"IF NOT ERRORLEVEL {status} GOTO BAD"] if status else []),
            *(start_mouse if not mouse_first else []),
            *(["DIR C:\\ > COM1", "IF ERRORLEVEL 1 GOTO BAD",
               "TYPE C:\\HELLO.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
               *mouse_motion,
               "ROCHECK > COM1", "IF ERRORLEVEL 1 GOTO BAD",
               "TYPE C:\\HELLO.TXT > COM1", "IF ERRORLEVEL 1 GOTO BAD"]
               if status == 0 else []),
            # Missing companion refuses before any claims, so both unload.
            # Successful/ambiguous trials leave custody held until power-off.
            *([f"{client} > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD"]
              if not absent_companion else []),
            f"JLOAD -u {client}.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD" if absent_companion else "IF NOT ERRORLEVEL 1 GOTO BAD",
            *(["JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD"] if mouse_dir else []),
            "JLOAD -u FRES.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD" if absent_companion else "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ECHO EHCI-FAT-PASS > COM1", "GOTO DONE", ":BAD",
            "ECHO EHCI-FAT-BAD > COM1", ":DONE", "ECHO EHCI-FAT-DONE > COM1", "",
        ]
        batch.write_bytes("\r\n".join(commands).encode("ascii"))
        for source, dest in [
            (root / f"out/{client}.JLM", f"{client}.JLM"),
            (root / f"out/{client}.COM", f"{client}.COM"),
            (root / f"out/{driver}", driver),
            (broker, "FRES.JLM"), (batch, "AUTOEXEC.BAT"),
        ]:
            copy_in(source, dest)
        args = [
            "qemu-system-i386", "-machine", "q35,usb=off" if shared else "pc", "-cpu", "pentium3", "-accel", "tcg", "-m", "64",
            "-display", "none", "-no-reboot", "-monitor", "none", "-nic", "none",
            "-bios", str(bios), "-serial", f"file:{log}", "-drive",
            f"file={image},format=raw,if=floppy", "-boot", "a",
        ]
        if shared:
            args += ["-device", "ich9-usb-ehci1,id=ehci,addr=05.7,multifunction=on",
                     "-device", "pci-ohci,id=c0,addr=05.0,multifunction=on,masterbus=ehci.0,firstport=0,num-ports=3",
                     "-device", "usb-mouse,bus=ehci.0,port=2,usb_version=1"]
            if not absent_companion:
                args += ["-device", "pci-ohci,id=c1,addr=05.1,multifunction=on,masterbus=ehci.0,firstport=3,num-ports=3",
                         "-device", "usb-kbd,bus=ehci.0,port=5,usb_version=1", "-qmp", "stdio"]
        else:
            args += ["-device", "usb-ehci,id=ehci"]
        if mouse_dir:
            args += ["-device", "pci-ohci,id=ohci", "-device", "usb-mouse,bus=ohci.0,port=1",
                     "-qmp", "stdio"]
        if medium != "absent":
            disk = tmp / "stick.img"
            with disk.open("wb") as f:
                f.truncate(4 * 1024 * 1024)
            if medium == "fat12" or old_owner:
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
        release_mouse = None
        released = False
        with (out / f"ehci-fat-{name}-stderr.txt").open("wb") as stderr:
            io = subprocess.PIPE if (mouse_dir or shared) else subprocess.DEVNULL
            proc = subprocess.Popen(args, stdin=io, stdout=io, stderr=stderr)
            try:
                deadline = time.monotonic() + 70
                while time.monotonic() < deadline:
                    if log.exists():
                        serial = log.read_text(errors="replace")
                    if (mouse_dir or shared) and release_mouse is None and "M33TEST: awaiting" in serial:
                        release_mouse = qmp_mouse(proc)
                    if release_mouse is not None and not released and "M33TEST: release awaiting" in serial:
                        release_mouse()
                        released = True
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
        print(f"--- {name} ---\n{serial}", flush=True)
        statuses = [line for line in serial.splitlines() if line.startswith(f"{client}: status=")]
        expected = [f"{client}: status={status}"] + ([] if absent_companion else [f"{client}: status=7"])
        if statuses != expected or "EHCI-FAT-DONE" not in serial or "EHCI-FAT-PASS" not in serial:
            raise SystemExit(f"EHCI {medium}: failed, observed {statuses!r}")
        if status == 0 and ("USBEHCIFAT" not in serial or serial.splitlines().count(marker) != 2
                            or "Directory of C:" not in serial or "DOS-C-WRITE-PROTECTED" not in serial):
            raise SystemExit("EHCI FAT12 drive listing or repeated file contents missing")
        if status != 0 and marker in serial:
            raise SystemExit("EHCI refused medium unexpectedly served the file")
        if mouse_dir:
            event = "M33TEST: button=1 relative=13,-7 cleared=1 range=verified"
            if ("USBM33: status=0" not in serial or event not in serial
                    or not serial.index(marker) < serial.index(event) < serial.rindex(marker)
                    or (released and "M33TEST: release=verified" not in serial)):
                raise SystemExit("OHCI mouse report missing between EHCI reads")
        if shared and not absent_companion:
            event = ("M33OLD: owner unchanged" if old_owner else
                     "M33TEST: button=1 relative=13,-7 cleared=1 range=verified")
            must_have = (("SHRM33: status=5",) if old_owner else
                         ("SHRM33: status=0", "M33TEST: release=verified"))
            if (event not in serial or any(proof not in serial for proof in must_have)
                    or not serial.index(marker) < serial.index(event) < serial.rindex(marker)):
                raise SystemExit("Shared OHCI INT 33h verdict missing between EHCI reads")
        print(f"EHCI {name}: PASS", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("bios", type=Path)
    parser.add_argument("broker", type=Path)
    parser.add_argument("--out", type=Path, default=Path("out/ehci-fat-qemu"))
    parser.add_argument("--ohci-mouse-dir", type=Path,
                        help="run coexistence with verified USBEMU.JLM, USBM33.COM, M33TEST.COM")
    parser.add_argument("--shared-companions", action="store_true")
    opts = parser.parse_args()
    opts.out.mkdir(parents=True, exist_ok=True)
    base, bios, broker, out = (p.resolve() for p in (opts.base, opts.bios, opts.broker, opts.out))
    if opts.shared_companions:
        if opts.ohci_mouse_dir:
            parser.error("shared fixture owns both companion functions")
        for media in ("fat12", "old-owner", "no-companion"):
            run(base, bios, broker, out, media, shared=True)
    elif opts.ohci_mouse_dir:
        for mouse_first in (False, True):
            run(base, bios, broker, out, "fat12", opts.ohci_mouse_dir.resolve(), mouse_first)
    else:
        for media in ("fat12", "blank", "absent"):
            run(base, bios, broker, out, media)
