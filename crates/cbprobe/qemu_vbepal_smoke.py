"""Palette/DAC leg (VBEPAL, ops 0x18-0x1B) smoke: JLOAD the pinned
VBE.JLM under QEMU std VGA and run VBEPAL.COM.

The pinned JLM is the gate-built v1.4 artifact (out/VBE-V14.JLM).
QEMU has no Trident, so this run qualifies the flags-off refusal
profile: both families refuse UNSUPPORTED (6) - including the
SECONDARY probe, whose silicon answer is the same code by a
different check - the range probe answers 6 here and
INVALID_RECT (4) on silicon (the controller check runs first),
all DAC write-backs stay at their zeroed initial values, and the
restore calls refuse identically before ReleaseHw succeeds. The
Trident expectation set - palette sets landing, DAC write-back
actual=6, sub-6 clamp - is qualified on DynaBook silicon by the
attended leg, not here. This run also proves the 800x600x8
indexed mode is found and painted under SeaBIOS.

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
    with tempfile.TemporaryDirectory(prefix="vbepal-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            (PINNED_JLM, "VBE.JLM"),
            ("VBEPAL.COM", "VBEPAL.COM"),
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
                b"VBEPAL.COM > COM1\r\n"
                b"ECHO VBEPAL_DONE > COM1\r\n",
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

        log = td_path / "vbepal.log"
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
                    if "VBEPAL_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBEPAL mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+) "
            r"trident=(?P<trident>\d+)"
        )
        line2 = re.compile(
            r"VBEPAL dcap=(?P<dcap>\d+) "
            r"pcap=(?P<pcap>\d+) "
            r"dg0=(?P<dg0>\d+) "
            r"dg0b=(?P<dg0b>\d+) "
            r"dgsw=(?P<dgsw>\d+) "
            r"pal=(?P<pal>\d+) "
            r"palg=(?P<palg>\d+) "
            r"dac8=(?P<dac8>\d+) "
            r"dac8a=(?P<dac8a>\d+) "
            r"dg1=(?P<dg1>\d+) "
            r"dg1b=(?P<dg1b>\d+) "
            r"dac4=(?P<dac4>\d+) "
            r"dac4a=(?P<dac4a>\d+)"
        )
        line3 = re.compile(
            r"VBEPAL psec=(?P<psec>\d+) "
            r"prng=(?P<prng>\d+) "
            r"pget=(?P<pget>\d+) "
            r"pres=(?P<pres>\d+) "
            r"dres=(?P<dres>\d+) "
            r"rel=(?P<rel>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = m3 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2
            m3 = line3.search(line) or m3

        checks = [("VBEPAL field line reported", m1 is not None)]
        checks.append((
            "v1.4 provider (abi=00010004)",
            m1 is not None and m1.group("abi") == "00010004",
        ))
        checks.append((
            "no Trident under QEMU (trident=0)",
            m1 is not None and m1.group("trident") == "0",
        ))
        checks.append((
            "800x600x8 mode found (mode=0103)",
            m1 is not None and m1.group("mode") == "0103",
        ))
        expected2 = {
            "dcap": "0", "pcap": "1", "dg0": "6", "dg0b": "0",
            "dgsw": "0", "pal": "6", "palg": "6", "dac8": "6",
            "dac8a": "0", "dg1": "6", "dg1b": "0", "dac4": "6",
            "dac4a": "0",
        }
        checks.append((
            "line-2 refusal profile (families 6, write-backs untouched, palette cap lit since the Phase 4 flip, dac dark)",
            m2 is not None
            and all(m2.group(name) == want for name, want in expected2.items()),
        ))
        expected3 = {
            "psec": "6", "prng": "6", "pget": "6", "pres": "6",
            "dres": "6", "rel": "0", "fail": "0",
        }
        checks.append((
            "line-3 refusal profile (all probes 6, release 0)",
            m3 is not None
            and all(m3.group(name) == want for name, want in expected3.items()),
        ))
        checks.append(("guest reached end", "VBEPAL_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbepal] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
