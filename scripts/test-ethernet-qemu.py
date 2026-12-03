#!/usr/bin/env python3
"""Run standalone Intel Ethernet in a scratch FreeDOS guest, not a host LAN."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import zipfile

END = "ETHSMOKE-DONE"
ETH = "I8255X.JLM"
FRES = "FRES.JLM"


def load(name):
    return f"JLOAD {name}"


def unload(name):
    return f"JLOAD -u {name}"


def report(name, event):
    return f"JLoad: '{name}' {event}."


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--boot-floppy", required=True, type=Path)
    parser.add_argument("--jemm-zip", required=True, type=Path)
    parser.add_argument("--bin-dir", type=Path, default=Path("out"))
    parser.add_argument("--integrated", action="store_true", help="also verify both integrated/standalone load orders")
    parser.add_argument("--cardbus", action="store_true", help="also verify one FRES can serve Ethernet and CardBus")
    opt = parser.parse_args()

    def run(root, name, commands, nic, expected, extra=()):
        work = root / name
        work.mkdir()
        floppy = work / "test.img"
        shutil.copyfile(opt.boot_floppy, floppy)
        copy = ["mcopy", "-o", "-i", str(floppy)]
        subprocess.run([*copy, "::/FREEDOS/BIN/COMMAND.COM", str(work / "COMMAND.COM")], check=True)
        with zipfile.ZipFile(opt.jemm_zip) as zf:
            for app in ("JEMMEX.EXE", "JLOAD.EXE"):
                (work / app).write_bytes(zf.read(app))
        config = ["DEVICE=JEMMEX.EXE NOEMS D=64", "DOS=HIGH,UMB",
                  r"SHELL=COMMAND.COM /P=A:\AUTOEXEC.BAT /E:512 /F"]
        for filename, lines in (
            ("FDCONFIG.SYS", config),
            ("AUTOEXEC.BAT", ["@ECHO OFF", *(f"{c} > COM1" for c in commands), f"ECHO {END} > COM1"]),
        ):
            (work / filename).write_bytes(("\r\n".join(lines) + "\r\n").encode("ascii"))
        boot = ("COMMAND.COM", "JEMMEX.EXE", "JLOAD.EXE", "FDCONFIG.SYS", "AUTOEXEC.BAT")
        modules = (FRES, ETH, "ETHINIT.COM", "NTEST.COM", *extra)
        subprocess.run([*copy, *(str(work / f) for f in boot),
                        *(str(opt.bin_dir / f) for f in modules), "::"], check=True)
        log = work / "serial.log"
        qemu = [
            "qemu-system-i386", "-machine", "pc", "-cpu", "pentium3",
            "-accel", "tcg", "-m", "64", "-display", "none", "-no-reboot",
            "-monitor", "none", "-serial", f"file:{log}", "-snapshot",
            "-drive", f"file={floppy},format=raw,if=floppy", "-boot", "a", "-nic", "none",
        ]
        if nic:
            # Only the emulated gateway answers this ARP test. No host or LAN access.
            qemu.extend(["-netdev", "user,id=n0,restrict=on", "-device", "i82550,netdev=n0"])
        with subprocess.Popen(qemu, stdout=subprocess.DEVNULL) as proc:
            try:
                deadline = time.monotonic() + 35
                rows = []
                while time.monotonic() < deadline and proc.poll() is None:
                    if log.exists():
                        rows = [line.strip() for line in log.read_text(errors="replace").splitlines()]
                        if rows and rows[-1] == END:
                            break
                    time.sleep(0.1)
                transcript = "\n".join(rows)
                print(f"--- {name} ---\n{transcript}")
                remaining = iter(rows)
                for wanted in (*expected, END):
                    if not any(row.startswith(wanted) for row in remaining):
                        raise RuntimeError(f"{name}: missing ordered result {wanted!r}")
                print(f"{name}: PASS")
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()

    with tempfile.TemporaryDirectory(prefix="eth-qemu-") as tmp:
        root = Path(tmp)
        cycle = [load(FRES), load(ETH), "ETHINIT", "NTEST", unload(ETH), "NTEST", unload(FRES)]
        success = [report(FRES, "loaded successfully"), report(ETH, "loaded successfully"),
                   "ETHINIT: status=0", "NTEST: mac=52-54-00", "NTEST: PASS",
                   report(ETH, "unloaded successfully"), "NTEST: found=0",
                   report(FRES, "unloaded successfully")]
        run(root, "standalone-reinstall", cycle * 2, True, success * 2)
        run(root, "missing-fres", [load(ETH), "ETHINIT"], True,
            [report(ETH, "failed to load"), "ETHINIT: status=9"])
        run(root, "missing-nic", [load(FRES), load(ETH), "ETHINIT", unload(ETH), unload(FRES)], False,
            [report(FRES, "loaded successfully"), report(ETH, "loaded successfully"),
             "ETHINIT: status=1", report(ETH, "unloaded successfully"), report(FRES, "unloaded successfully")])
        if opt.cardbus:
            cb = "CARDBUS.JLM"
            run(root, "shared-broker", [
                load(FRES), load(cb), load(ETH), "ETHINIT", "NTEST",
                unload(FRES), unload(ETH), unload(FRES), unload(cb), unload(FRES),
            ], True, [
                report(FRES, "loaded successfully"), report(cb, "loaded successfully"),
                report(ETH, "loaded successfully"), "ETHINIT: status=0", "NTEST: PASS",
                report(FRES, "failed to unload"), report(ETH, "unloaded successfully"),
                report(FRES, "failed to unload"), report(cb, "unloaded successfully"),
                report(FRES, "unloaded successfully"),
            ], extra=(cb,))
        if opt.integrated:
            core = "FERRIC.JLM"
            run(root, "standalone-first", [load(FRES), load(ETH), load(core), unload(ETH), unload(FRES)], False,
                [report(FRES, "loaded successfully"), report(ETH, "loaded successfully"),
                 report(core, "failed to load"), report(ETH, "unloaded successfully"),
                 report(FRES, "unloaded successfully")], extra=(core,))
            run(root, "integrated-first", [load(core), load(FRES), load(ETH), unload(FRES), unload(core)], False,
                [report(core, "loaded successfully"), report(FRES, "loaded successfully"),
                 report(ETH, "failed to load"), report(FRES, "unloaded successfully"),
                 report(core, "unloaded successfully")], extra=(core,))


if __name__ == "__main__":
    main()
