"""Hardware-cursor qualification probe smoke: run VBECURP2.COM under
QEMU std VGA and check its no-Trident path.

QEMU has NO Trident hardware: there is no 1023:8820 device in the
emulated PCI space, so the client must take its designed absent path
— log that the register probes are skipped and exit cleanly with
VBECURP2_DONE failures=0. This smoke therefore proves NOTHING about
the register questions the probe exists to answer (the cursor
colour layout at CRTC 0x48-0x4F, whether the BAR1 MMIO mirror
returns the live CRTC index, and — new in v2 — whether the mirror's
data read of CRTC 0x39 returns the live value, which decides what
release_hw's read-modify-write would write back). Those are
answered only by the log of a run on the DynaBook's real 8820, in a
later separately-cleared leg.
What this smoke does prove: the client assembles into a working COM,
its PCI scan runs to completion without hanging or faulting on a
machine with no matching device, the graceful-degradation log lines
are emitted in the expected shape, and it exits 0.

The base image is the parent project's Ferric DOS PXE floppy
(out/ferric-dos-pxe.img, built by the parent image pipeline — this
repo does not build it). VBECURP2.COM is copied in from out/; no
VBE.JLM is loaded, because the probe talks to the hardware directly
and must not depend on the driver it is qualifying support for.
"""
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    base_img = root / "out" / "ferric-dos-pxe.img"
    with tempfile.TemporaryDirectory(prefix="vbecurp2-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        subprocess.run(
            ["mcopy", "-o", "-i", str(test_img), str(root / "out" / "VBECURP2.COM"), "::/VBECURP2.COM"],
            check=True,
        )
        for filename, before, after in (
            ("CONFIG.SYS", b"MENUDEFAULT=0,3", b"MENUDEFAULT=2,1"),
            (
                "AUTOEXEC.BAT",
                b"MTEST.COM STATUS\r\n",
                b"MTEST.COM STATUS\r\n"
                b"VBECURP2.COM > COM1\r\n"
                b"ECHO VBECURP2_END > COM1\r\n",
            ),
        ):
            path = td_path / filename
            subprocess.run(
                ["mcopy", "-o", "-i", str(test_img), "::/" + filename, str(path)],
                check=True,
            )
            data = path.read_bytes()
            if data.count(before) != 1:
                raise ValueError(f"Expected one {before!r} in {filename}")
            path.write_bytes(data.replace(before, after))
            subprocess.run(
                ["mcopy", "-o", "-i", str(test_img), str(path), "::/" + filename],
                check=True,
            )

        log = td_path / "vbecurp2.log"
        proc = subprocess.Popen(
            [
                "qemu-system-i386", "-cpu", "pentium3", "-machine", "pc",
                "-vga", "std",
                "-m", "64", "-accel", "tcg", "-display", "none",
                "-boot", "a",
                "-serial", f"file:{log}",
                "-drive", f"file={test_img},format=raw,if=floppy",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            deadline = time.time() + 600.0
            text = ""
            while time.time() < deadline:
                if log.exists():
                    text = log.read_text(errors="replace")
                    if "VBECURP2_END" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        done = re.search(r"VBECURP2_DONE failures=(?P<failures>\d+)", text)
        checks = [
            (
                "absent-hardware line reported",
                "VBECURP2 pci=absent (1023:8820 not found)" in text,
            ),
            (
                "register probes explicitly skipped",
                "register probes skipped: no Trident hardware" in text,
            ),
            (
                "no present-device line (QEMU std VGA is not a Trident)",
                "VBECURP2 pci=present" not in text,
            ),
            (
                "VBECURP2_DONE failures=0",
                done is not None and done.group("failures") == "0",
            ),
            ("guest reached end", "VBECURP2_END" in text),
        ]
        ok = True
        for name, passed in checks:
            print(f"[vbecurp2] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
