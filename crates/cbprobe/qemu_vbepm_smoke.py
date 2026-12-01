"""Power leg (VBEPM, ops 0x1E/0x1F) smoke: JLOAD the pinned
VBE.JLM under QEMU std VGA and run VBEPM.COM.

The pinned JLM is the gate-built v1.3 artifact (out/VBE-V13.JLM).
QEMU has no Trident, so the power family answers
NOT_CONFIGURED (2), the mask stays 0, and the mask-driven leg
logs that as the complete verdict: no refusal probes, no state
attempts, every attempt field at its FFFFh not-run sentinel,
failures=0. The same profile is what the shipped build produces
on silicon (there with pmget=0 and a probed controller); the
advertised-state cycling is qualified on DynaBook silicon
against a qualification build, not here. VBEPM is real-mode
only, so this run also proves the leg works in a profile with
no mode work at all.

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
PINNED_JLM = "VBE-V13.JLM"


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    base_img = root / "out" / "ferric-dos-pxe.img"
    with tempfile.TemporaryDirectory(prefix="vbepm-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            (PINNED_JLM, "VBE.JLM"),
            ("VBEPM.COM", "VBEPM.COM"),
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
                b"VBEPM.COM > COM1\r\n"
                b"ECHO VBEPM_DONE > COM1\r\n",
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

        log = td_path / "vbepm.log"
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
                    if "VBEPM_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBEPM abi=(?P<abi>[0-9A-F]+) "
            r"trident=(?P<trident>\d+) "
            r"backend=(?P<backend>\d+) "
            r"pcap=(?P<pcap>\d+)"
        )
        line2 = re.compile(
            r"VBEPM pmget=(?P<pmget>\d+) "
            r"mask=(?P<mask>\d+) "
            r"current=(?P<current>\d+) "
            r"pmver=(?P<pmver>\d+)"
        )
        line3 = re.compile(
            r"VBEPM pmund=(?P<pmund>\d+) "
            r"pmred=(?P<pmred>\d+) "
            r"st1=(?P<st1>\d+) "
            r"on1=(?P<on1>\d+) "
            r"st2=(?P<st2>\d+) "
            r"on2=(?P<on2>\d+) "
            r"st4=(?P<st4>\d+) "
            r"on4=(?P<on4>\d+) "
            r"st8=(?P<st8>\d+) "
            r"on8=(?P<on8>\d+) "
            r"onf=(?P<onf>\d+) "
            r"get2=(?P<get2>\d+) "
            r"cur2=(?P<cur2>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = m3 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2
            m3 = line3.search(line) or m3

        checks = [("VBEPM field line reported", m1 is not None)]
        checks.append((
            "v1.3 provider (abi=00010003)",
            m1 is not None and m1.group("abi") == "00010003",
        ))
        checks.append((
            "no Trident under QEMU (trident=0)",
            m1 is not None and m1.group("trident") == "0",
        ))
        checks.append((
            "power cap dark (pcap=0)",
            m1 is not None and m1.group("pcap") == "0",
        ))
        expected2 = {
            "pmget": "2", "mask": "0", "current": "0", "pmver": "0",
        }
        checks.append((
            "line-2 verdict (family NOT_CONFIGURED, mask 0)",
            m2 is not None
            and all(m2.group(name) == want for name, want in expected2.items()),
        ))
        expected3 = {
            "pmund": "65535", "pmred": "65535", "st1": "65535",
            "on1": "65535", "st2": "65535", "on2": "65535",
            "st4": "65535", "on4": "65535", "st8": "65535",
            "on8": "65535", "onf": "65535", "get2": "65535",
            "cur2": "0", "fail": "0",
        }
        checks.append((
            "line-3 verdict (nothing attempted, failures=0)",
            m3 is not None
            and all(m3.group(name) == want for name, want in expected3.items()),
        ))
        checks.append(("guest reached end", "VBEPM_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbepm] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
