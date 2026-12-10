#!/usr/bin/env python3
"""USBHOST inventory, refusal, and unstarted resource ownership in FreeDOS."""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DONE = "USBHOST-DONE"
OK = "USBHOST-CHECKS-OK"

def run(base: Path, output: Path, name: str, commands: list[str], devices: bool, want: list[str], *, bios: Path | None = None,
        counts: dict[str, int] | None = None,
        hub_hid: bool = False, mass_storage: bool = False, seed_sector: bool = False,
        fat_storage: bool = False, want_patterns: tuple[str, ...] = ()):
    with tempfile.TemporaryDirectory(prefix="usbhost-qemu-") as work:
        work = Path(work)
        image, log = work / "qemu.img", output / f"{name}.log"
        if log.exists():
            log.unlink()
        shutil.copyfile(base, image)
        if fat_storage:
            config = work / "CONFIG.SYS"
            subprocess.run(["mcopy", "-i", str(image), "::/CONFIG.SYS", str(config)], check=True)
            config.write_bytes(config.read_bytes() + b"DEVICE=USBRO.SYS\r\n")
            subprocess.run(["mcopy", "-o", "-i", str(image), str(config), "::/CONFIG.SYS"], check=True)
        script = ["@ECHO OFF", *commands, f"ECHO {OK} > COM1", "GOTO END",
                  ":BAD", "ECHO USBHOST-CHECKS-BAD > COM1", ":END", f"ECHO {DONE} > COM1", ""]
        bat = work / "AUTOEXEC.BAT"
        bat.write_bytes("\r\n".join(script).encode("ascii"))
        subprocess.run(["mcopy", "-o", "-i", str(image), str(bat), "::/AUTOEXEC.BAT"], check=True)
        args = ["qemu-system-i386", "-machine", "pc", "-cpu", "pentium3",
                "-accel", "tcg", "-m", "64", "-display", "none", "-no-reboot",
                "-serial", f"file:{log}", "-monitor", "none", "-nic", "none",
                "-drive", f"file={image},format=raw,if=floppy", "-boot", "a"]
        if devices:
            args += ["-device", "pci-ohci,id=ohci", "-device", "usb-ehci"]
        if hub_hid:
            args += ["-device", "usb-hub,bus=ohci.0,port=1",
                     "-device", "usb-mouse,bus=ohci.0,port=1.1",
                     "-device", "usb-kbd,bus=ohci.0,port=1.2"]
        if mass_storage:
            stick = work / "empty-usb.img"
            with stick.open("wb") as drive:
                drive.truncate(4 * 1024 * 1024)
                if seed_sector:
                    drive.seek(7 * 512)
                    drive.write(bytes(((i * 17 + 3) ^ (i >> 3)) & 255 for i in range(512)))
            if fat_storage:
                subprocess.run(["mkfs.fat", "-F", "12", "-n", "USBREADONLY", str(stick)], check=True)
                payload = work / "HELLO.TXT"
                payload.write_bytes(b"FERRIC-STANDALONE-USB-FAT-READ\r\n")
                subprocess.run(["mcopy", "-i", str(stick), str(payload), "::/HELLO.TXT"], check=True)
            args += ["-drive", f"file={stick},format=raw,if=none,readonly=on,id=stick",
                     "-device", "usb-storage,bus=ohci.0,port=1.3,drive=stick"]
        if bios is not None:
            args += ["-bios", str(bios)]
        serial = ""
        with (output / f"{name}-stderr.txt").open("wb") as stderr:
            proc = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=stderr)
            try:
                stop = time.monotonic() + 70
                while time.monotonic() < stop:
                    if log.exists():
                        serial = log.read_text(errors="replace")
                    if DONE in serial or proc.poll() is not None:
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
        print(f"--- {name} serial ---\n{serial}", flush=True)
        missing = [line for line in [*want, OK, DONE] if line not in serial]
        missing.extend(pattern for pattern in want_patterns if not re.search(pattern, serial))
        if missing or "USBHOST-CHECKS-BAD" in serial:
            raise SystemExit(f"{name}: FAIL; missing {missing}")
        for line, count in (counts or {}).items():
            if serial.count(line) != count:
                raise SystemExit(f"{name}: FAIL; expected {count} occurrences of {line!r}")
        print(f"{name}: PASS", flush=True)

def main():
    base, output = map(Path, sys.argv[1:3])
    prepare = sys.argv[3:] == ["--prepare"]
    emulated = sys.argv[3:] == ["--emulated"]
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    if emulated:
        bios = Path(os.environ["FERRIC_USB_IDLE_BIOS"]).resolve(strict=True)
        for name, attached, count, classes in (
            ("emulated-ohci-hub-hid-storage", True, "04", "07"),
            ("emulated-ohci-empty", False, "00", "00"),
        ):
            run(base, output, name, [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBRUN > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBRUN > COM1", "IF ERRORLEVEL 8 GOTO BAD", "IF NOT ERRORLEVEL 7 GOTO BAD",
            ], True, [f"USBRUN: status=0 devices={count} classes={classes}",
                      "JLoad: 'USBEMU.JLM' failed to unload.", "USBINFO: status=0",
                      "USBRUN: status=7"],
                bios=bios, hub_hid=attached, mass_storage=attached)
        for seeded in (True, False):
            status = 0 if seeded else 8
            proof = "USBREAD: status=0 devices=04 classes=07 sector=7 bytes=512 verified"
            run(base, output, "emulated-ohci-read-" + ("seeded" if seeded else "blank"), [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBREAD > COM1", f"IF ERRORLEVEL {status + 1} GOTO BAD",
                *(["IF NOT ERRORLEVEL 8 GOTO BAD"] if not seeded else []),
                "JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            ], True, [proof if seeded else "USBREAD: status=8",
                      "JLoad: 'USBEMU.JLM' failed to unload."],
                bios=bios, hub_hid=True, mass_storage=True, seed_sector=seeded,
                counts={"verified": int(seeded)})
        run(base, output, "emulated-ohci-dos-fat", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBFAT > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "DIR C:\\ > COM1", "TYPE C:\\HELLO.TXT > COM1",
            "JLOAD -u USBEMU.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBFAT: status=0 devices=04 classes=07", "USBREADONLY",
                  "FERRIC-STANDALONE-USB-FAT-READ", "JLoad: 'USBEMU.JLM' failed to unload."],
            bios=bios, hub_hid=True, mass_storage=True, fat_storage=True)
        run(base, output, "emulated-ohci-no-broker", [
            "JLOAD USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBRUN > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD -u USBEMU.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBRUN: status=4"], bios=bios, hub_hid=True)
        return
    run(base, output, "inventory", [
        "USBINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
        "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    ], True, ["USBINFO: status=9", "USBINFO: status=0 ohci=0001 ehci=0001"])
    run(base, output, "no-controller", [
        "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    ], False, ["USBINFO: status=0 ohci=0000 ehci=0000"])
    run(base, output, "legacy-refusal", [
        "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD USBHOST.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    ], True, ["USBINFO: status=9"])
    run(base, output, "late-legacy-refusal", [
        "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        "USBINFO > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
    ], True, ["USBINFO: status=0 ohci=0001 ehci=0001", "USBINFO: status=5"])
    if prepare:
        if bios := os.environ.get("FERRIC_USB_IDLE_BIOS"):
            run(base, output, "shared-enumeration", [
                "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBPROBE > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, [
                "USBPROBE: present=1 stage=5 id=106B:003F",
                "devs=3 hubs=1",
                "USBPROBE: active (mouse=1 kbd=1 msc=0)",
            ], bios=Path(bios).resolve(), hub_hid=True, want_patterns=(
                r"par=1:1 .*if=03/01/02 .*\[MOUSE\]",
                r"par=1:2 .*if=03/01/01 .*\[KBD\]",
            ))
            # This BIOS assigns PCI BARs normally, but does not activate USB.
            # No guest setup tool writes PCI command bits on behalf of this test.
            run(base, output, "prepare-idle-ohci", [
                "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBINFO > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBPREP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "USBPREP > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ], True, [
                "USBINFO: status=0 ohci=0001 ehci=0001",
                "JLoad: 'USBHOST.JLM' unloaded successfully.",
                "JLoad: 'FRES.JLM' unloaded successfully.",
            ], bios=Path(bios).resolve(), counts={"USBPREP: status=0": 2})
        run(base, output, "prepare-no-controller", [
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], False, ["USBPREP: status=3"])
        run(base, output, "prepare-broker-absent", [
            "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD -u USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
        ], True, ["USBPREP: status=4"])
        run(base, output, "prepare-legacy-late-refusal", [
            "JLOAD USBHOST.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "USBPREP > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
        ], True, ["USBPREP: status=5"])

if __name__ == "__main__":
    main()
