"""Display-start leg (VBESTART, ops 0x14/0x15) smoke: JLOAD the
pinned VBE.JLM under QEMU std VGA and run VBESTART.COM.

The pinned JLM is the gate-built v1.4 artifact (out/VBE-V14.JLM).
QEMU has no Trident, so this run qualifies the flags-off refusal
profile the silicon leg will meet in the shipped build: the
register family refuses UNSUPPORTED (6), the flag-ordering
refusals (SCHEDULED, unknown bit) still answer INVALID_RECT (4)
because flag validation precedes the controller check, the
cursor probe acquire is refused UNSUPPORTED (6) because no
controller is probed at all (on silicon the same probe answers
NOT_CONFIGURED (2): probed, but no reservation held), and the
obligation
check stays at its not-run sentinel with the reservation page
computed from mode geometry alone (page 4 of the 962,560-byte
rounded frame = 3,850,240). The Trident expectation set -
flip, readback, obligation refusal - is qualified on DynaBook
silicon by the attended leg, not here.

The base image is the parent project's Ferric DOS PXE floppy
(out/ferric-dos-pxe.img, built by the parent image pipeline -
this repo does not build it).
"""
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

# The JLM this smoke pins, copied into the image as VBE.JLM.
PINNED_JLM = "VBE-V14.JLM"


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    base_img = root / "out" / "ferric-dos-pxe.img"
    with tempfile.TemporaryDirectory(prefix="vbestart-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            (PINNED_JLM, "VBE.JLM"),
            ("VBESTART.COM", "VBESTART.COM"),
        ):
            subprocess.run(
                ["mcopy", "-o", "-i", str(test_img), str(root / "out" / source), "::/" + dest],
                check=True,
            )
        for filename, before, after in (
            ("CONFIG.SYS", b"MENUDEFAULT=0,3", b"MENUDEFAULT=2,1"),
            (
                "AUTOEXEC.BAT",
                b"MTEST.COM STATUS\r\n",
                b"MTEST.COM STATUS\r\n"
                b"JLOAD.EXE VBE.JLM > COM1\r\n"
                b"VBESTART.COM > COM1\r\n"
                b"ECHO VBESTART_DONE > COM1\r\n",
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

        log = td_path / "vbestart.log"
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
            deadline = time.time() + 240.0
            text = ""
            while time.time() < deadline:
                if log.exists():
                    text = log.read_text(errors="replace")
                    if "VBESTART_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBESTART mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+) "
            r"trident=(?P<trident>\d+)"
        )
        line2 = re.compile(
            r"VBESTART cfg=(?P<cfg>\d+) "
            r"dscap=(?P<dscap>\d+) "
            r"curcap=(?P<curcap>\d+) "
            r"dg0=(?P<dg0>\d+) "
            r"ds=(?P<ds>\d+) "
            r"dg1=(?P<dg1>\d+) "
            r"ds0=(?P<ds0>\d+) "
            r"dss=(?P<dss>\d+) "
            r"dsx=(?P<dsx>\d+) "
            r"dsm=(?P<dsm>\d+)"
        )
        line3 = re.compile(
            r"VBESTART pacq=(?P<pacq>\d+) "
            r"acq=(?P<acq>\d+) "
            r"ob=(?P<ob>\d+) "
            r"obpage=(?P<obpage>\d+) "
            r"currel=(?P<currel>\d+) "
            r"rel=(?P<rel>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = m3 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2
            m3 = line3.search(line) or m3

        checks = [("VBESTART field line reported", m1 is not None)]
        checks.append((
            "v1.4 provider (abi=00010004)",
            m1 is not None and m1.group("abi") == "00010004",
        ))
        checks.append((
            "no Trident under QEMU (trident=0)",
            m1 is not None and m1.group("trident") == "0",
        ))
        checks.append((
            "RGB565 mode (red_shift=11)",
            m1 is not None and m1.group("rs") == "11",
        ))
        expected2 = {
            "cfg": "0", "dscap": "1", "curcap": "0", "dg0": "6",
            "ds": "6", "dg1": "6", "ds0": "6", "dss": "4",
            "dsx": "4", "dsm": "6",
        }
        checks.append((
            "line-2 refusal profile (family 6, flag refusals 4, display-start cap lit since the Phase 4 flip)",
            m2 is not None
            and all(m2.group(name) == want for name, want in expected2.items()),
        ))
        expected3 = {
            "pacq": "6", "acq": "65535", "ob": "65535",
            "obpage": "3850240", "currel": "65535", "rel": "0",
            "fail": "0",
        }
        checks.append((
            "line-3 refusal profile (probe acquire 6, obligation not run, page derived)",
            m3 is not None
            and all(m3.group(name) == want for name, want in expected3.items()),
        ))
        checks.append(("guest reached end", "VBESTART_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbestart] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
