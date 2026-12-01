"""Scanline leg (VBESCAN, ops 0x16/0x17) smoke: JLOAD the pinned
VBE.JLM under QEMU std VGA and run VBESCAN.COM.

The pinned JLM is the gate-built v1.3 artifact (out/VBE-V13.JLM).
QEMU has no Trident, so this run qualifies the flags-off refusal
profile: the scanline family refuses UNSUPPORTED (6) in both
sessions, surface creation still succeeds (the software path
advertises surfaces), the adoption-dependent steps stay at their
FFFFh not-run sentinels, the live surface is destroyed before
release, and the small-aperture session's negative set answers
the same code (6) it will answer on silicon - there by the
page-fit rule, here by the controller check, with the sgetb /
sgeta pair keeping the silicon reading unambiguous. The Trident
expectation set - adoption, geometry proof at the new pitch,
page-fit refusal - is qualified on DynaBook silicon by the
attended leg, not here.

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
    with tempfile.TemporaryDirectory(prefix="vbescan-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            (PINNED_JLM, "VBE.JLM"),
            ("VBESCAN.COM", "VBESCAN.COM"),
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
                b"VBESCAN.COM > COM1\r\n"
                b"ECHO VBESCAN_DONE > COM1\r\n",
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

        log = td_path / "vbescan.log"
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
                    if "VBESCAN_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBESCAN mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+) "
            r"trident=(?P<trident>\d+)"
        )
        line2 = re.compile(
            r"VBESCAN cfg=(?P<cfg>\d+) "
            r"scap=(?P<scap>\d+) "
            r"cs1=(?P<cs1>\d+) "
            r"sget=(?P<sget>\d+) "
            r"sset=(?P<sset>\d+) "
            r"actb=(?P<actb>\d+) "
            r"actp=(?P<actp>\d+) "
            r"sget2=(?P<sget2>\d+) "
            r"cs2=(?P<cs2>\d+) "
            r"fill=(?P<fill>\d+) "
            r"up=(?P<up>\d+) "
            r"geomis=(?P<geomis>\d+)"
        )
        line3 = re.compile(
            r"VBESCAN sres=(?P<sres>\d+) "
            r"sget3=(?P<sget3>\d+) "
            r"cfg2=(?P<cfg2>\d+) "
            r"cs3=(?P<cs3>\d+) "
            r"des=(?P<des>\d+) "
            r"rel1=(?P<rel1>\d+) "
            r"set2=(?P<set2>\d+) "
            r"sgetb=(?P<sgetb>\d+) "
            r"sneg=(?P<sneg>\d+) "
            r"sgeta=(?P<sgeta>\d+) "
            r"rel=(?P<rel>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = m3 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2
            m3 = line3.search(line) or m3

        checks = [("VBESCAN field line reported", m1 is not None)]
        checks.append((
            "v1.3 provider (abi=00010003)",
            m1 is not None and m1.group("abi") == "00010003",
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
            "cfg": "0", "scap": "0", "cs1": "0", "sget": "6",
            "sset": "6", "actb": "0", "actp": "0", "sget2": "65535",
            "cs2": "65535", "fill": "65535", "up": "65535",
            "geomis": "0",
        }
        checks.append((
            "line-2 refusal profile (create 0, family 6, adoption steps not run)",
            m2 is not None
            and all(m2.group(name) == want for name, want in expected2.items()),
        ))
        expected3 = {
            "sres": "65535", "sget3": "65535", "cfg2": "65535",
            "cs3": "65535", "des": "0", "rel1": "0", "set2": "0",
            "sgetb": "6", "sneg": "6", "sgeta": "6", "rel": "0",
            "fail": "0",
        }
        checks.append((
            "line-3 refusal profile (surface destroyed, session B family 6)",
            m3 is not None
            and all(m3.group(name) == want for name, want in expected3.items()),
        ))
        checks.append(("guest reached end", "VBESCAN_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbescan] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
