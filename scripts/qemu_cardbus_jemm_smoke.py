#!/usr/bin/env python3
"""Exercise the standalone/integrated loader boundary in an isolated DOS guest.

Input is the stock FreeDOS 1.4 144m/x86BOOT.img and a matching JEMMEX/JLOAD
pair from one Jemm package. Build the providers and integrated core first.
The emulator has no ToPIC bridge, networking, or pass-through hardware.
"""
import argparse
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import time
import zipfile


CASES = (
    ("NO_FRES", ("JLOAD CARDBUS.JLM", "CBSTART"), (
        "JLoad: 'CARDBUS.JLM' failed to load.", "CBSTART: status=9",
    )),
    ("CARDBUS_FIRST", (
        "JLOAD FRES.JLM", "JLOAD CARDBUS.JLM", "JLOAD FERRIC.JLM",
        "CBSTART", "CBSTOP", "JLOAD -u CARDBUS.JLM", "CBSTART",
        "JLOAD -u FRES.JLM",
    ), (
        "JLoad: 'FRES.JLM' loaded successfully.",
        "JLoad: 'CARDBUS.JLM' loaded successfully.",
        "JLoad: 'FERRIC.JLM' failed to load.",
        "CBSTART: status=5",
        "CBSTART: trace_hex=" + struct.pack("<6I", 1, 10, 5, *([0xffffffff] * 3)).hex().upper(),
        "CBSTOP: status=0",
        "JLoad: 'CARDBUS.JLM' unloaded successfully.",
        "CBSTART: status=9",
        "JLoad: 'FRES.JLM' unloaded successfully.",
    )),
    ("FERRIC_FIRST", (
        "JLOAD FERRIC.JLM", "JLOAD FRES.JLM", "JLOAD CARDBUS.JLM",
        "CBSTART", "JLOAD -u FERRIC.JLM", "JLOAD CARDBUS.JLM",
        "JLOAD -u CARDBUS.JLM", "JLOAD -u FRES.JLM",
    ), (
        "JLoad: 'FERRIC.JLM' loaded successfully.",
        "JLoad: 'FRES.JLM' loaded successfully.",
        "JLoad: 'CARDBUS.JLM' failed to load.",
        "CBSTART: status=9",
        "JLoad: 'FERRIC.JLM' unloaded successfully.",
        "JLoad: 'CARDBUS.JLM' loaded successfully.",
        "JLoad: 'CARDBUS.JLM' unloaded successfully.",
        "JLoad: 'FRES.JLM' unloaded successfully.",
    )),
)
END = "CARDBUS_SMOKE_DONE"


def verify(serial):
    lines = [line.strip() for line in serial.splitlines() if line.strip()]
    targets = []
    for marker, _, output in CASES:
        targets.extend([marker, *output])
    targets.append(END)
    if lines != targets:
        raise ValueError("unexpected serial transcript:\n" + serial)


def write_dos(path, lines):
    path.write_bytes(("\r\n".join(lines) + "\r\n").encode("ascii"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--boot-floppy", required=True, type=Path)
    parser.add_argument("--jemm-zip", required=True, type=Path)
    parser.add_argument("--bin-dir", type=Path, default=Path("out"))
    parser.add_argument("--qemu", default="qemu-system-i386")
    parser.add_argument("--mcopy", default="mcopy")
    parser.add_argument("--timeout", type=float, default=30)
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="cardbus-jemm-") as td:
        path = Path(td)
        image = path / "smoke.img"
        shutil.copyfile(args.boot_floppy, image)
        command = path / "COMMAND.COM"
        copy = [args.mcopy, "-o", "-i", str(image)]
        subprocess.run([*copy, "::/FREEDOS/BIN/COMMAND.COM", str(command)], check=True)
        with zipfile.ZipFile(args.jemm_zip) as archive:
            for name in ("JEMMEX.EXE", "JLOAD.EXE"):
                (path / name).write_bytes(archive.read("BIN/" + name))
        write_dos(path / "FDCONFIG.SYS", [
            "DEVICE=JEMMEX.EXE NOEMS D=64", "DOS=HIGH,UMB",
            r"SHELL=COMMAND.COM /P=A:\AUTOEXEC.BAT /E:512 /F",
        ])
        batch = ["@ECHO OFF"]
        for marker, commands, _ in CASES:
            batch.append("ECHO " + marker + " > COM1")
            batch.extend(command + " > COM1" for command in commands)
        write_dos(path / "AUTOEXEC.BAT", [*batch, "ECHO " + END + " > COM1"])
        binaries = ("FRES.JLM", "FERRIC.JLM", "CARDBUS.JLM", "CBSTART.COM", "CBSTOP.COM")
        boot_files = ("COMMAND.COM", "JEMMEX.EXE", "JLOAD.EXE", "FDCONFIG.SYS", "AUTOEXEC.BAT")
        subprocess.run([*copy, *map(str, (path / f for f in boot_files)),
                        *map(str, (args.bin_dir / f for f in binaries)), "::"], check=True)

        serial = path / "serial.log"
        stderr = path / "qemu-stderr.log"
        with stderr.open("wb") as errors, subprocess.Popen([
            args.qemu, "-machine", "pc", "-cpu", "pentium3", "-m", "64",
            "-accel", "tcg", "-display", "none", "-monitor", "none",
            "-nic", "none", "-snapshot", "-boot", "a",
            "-drive", f"file={image},format=raw,if=floppy",
            "-serial", f"file:{serial}",
        ], stdout=subprocess.DEVNULL, stderr=errors) as qemu:
            transcript = ""
            try:
                deadline = time.monotonic() + args.timeout
                while time.monotonic() < deadline:
                    if serial.exists():
                        transcript = serial.read_text(encoding="ascii", errors="replace")
                        if END in transcript and transcript.endswith("\n"):
                            verify(transcript)
                            print(transcript.rstrip())
                            print("PASS: Jemm load/unload, both exclusion orders, no-ToPIC refusal")
                            return
                    if qemu.poll() is not None:
                        break
                    time.sleep(0.1)
                raise RuntimeError(f"guest did not finish:\n{transcript}\n{stderr.read_text()}")
            finally:
                if qemu.poll() is None:
                    qemu.terminate()
                    try:
                        qemu.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        qemu.kill()
                        qemu.wait()


if __name__ == "__main__":
    main()
