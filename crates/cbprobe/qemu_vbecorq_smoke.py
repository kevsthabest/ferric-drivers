"""Core-ops (v1.3, ops 0x14-0x1F) smoke: JLOAD the pinned VBE.JLM
under QEMU std VGA and run VBECORQ.COM.

The pinned JLM is out/VBE-V12.JLM (ABI 1.2), so this run qualifies
the degrade path: VBECORQ must recognise the pre-1.3 provider, call
each of ops 20-31 once in real mode with a zeroed request block, be
refused UNSUPPORTED (6) by the dispatcher's unknown-opcode path for
every one, and exit with failures=0. That is the refusal contract
the v1.3 ops have to preserve - a v1.3 client meeting an older
provider gets a clean "not supported", never a crash or a stray
success.

The dispatched-path assertions below are written and ready, not
faked: when the pin moves to a gate-built v1.4 JLM (out/VBE-V14.JLM
or its successor), the same script takes the dispatched branch and
asserts the no-Trident expectation set (register families refuse
UNSUPPORTED, power refuses NOT_CONFIGURED, WindowControl answers
its deliberate INVALID_MODE, GetPaletteData refuses UNSUPPORTED,
scanline adoption is skipped so its follow-up rcs stay at the
FFFFh "not run" sentinel). The Trident expectation set is qualified
on DynaBook silicon by the VBESTART/VBESCAN/VBEPAL/VBEPM legs, not
here - QEMU has no Trident.

The base image is the parent project's Ferric DOS PXE floppy
(out/ferric-dos-pxe.img, built by the parent image pipeline - this
repo does not build it).
"""
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

# The JLM this smoke pins, copied into the image as VBE.JLM. Move
# this to the gate-built v1.4 artifact to activate the dispatched
# assertions.
PINNED_JLM = "VBE-V12.JLM"


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    base_img = root / "out" / "ferric-dos-pxe.img"
    with tempfile.TemporaryDirectory(prefix="vbecorq-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            (PINNED_JLM, "VBE.JLM"),
            ("VBECORQ.COM", "VBECORQ.COM"),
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
                b"VBECORQ.COM > COM1\r\n"
                b"ECHO VBECORQ_DONE > COM1\r\n",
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

        log = td_path / "vbecorq.log"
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
                    if "VBECORQ_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBECORQ mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+) "
            r"trident=(?P<trident>\d+)"
        )
        degrade = re.compile(
            r"VBECORQ degrade=1 "
            + " ".join(rf"rc{op}=(?P<rc{op}>\d+)" for op in range(20, 32))
            + r" failures=(?P<fail>\d+)"
        )
        line2 = re.compile(
            r"VBECORQ cfg=(?P<cfg>\d+) "
            r"cmode=(?P<cmode>\d+) "
            r"win=(?P<win>\d+) "
            r"win2=(?P<win2>\d+) "
            r"ds=(?P<ds>\d+) "
            r"dsget=(?P<dsget>\d+) "
            r"ds0=(?P<ds0>\d+) "
            r"sget=(?P<sget>\d+) "
            r"sset=(?P<sset>\d+) "
            r"sget2=(?P<sget2>\d+) "
            r"sres=(?P<sres>\d+)"
        )
        line3 = re.compile(
            r"VBECORQ dacset=(?P<dacset>\d+) "
            r"dacget=(?P<dacget>\d+) "
            r"palset=(?P<palset>\d+) "
            r"palget=(?P<palget>\d+) "
            r"pmget=(?P<pmget>\d+) "
            r"pmset=(?P<pmset>\d+) "
            r"pmund=(?P<pmund>\d+) "
            r"pmon=(?P<pmon>\d+) "
            r"rel=(?P<rel>\d+) "
            r"cmode2=(?P<cmode2>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = md = m2 = m3 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            md = degrade.search(line) or md
            m2 = line2.search(line) or m2
            m3 = line3.search(line) or m3

        checks = [("VBECORQ field line reported", m1 is not None)]
        if md is not None:
            # Degrade path: the pinned provider predates v1.3.
            checks.append((
                "pre-1.3 provider (abi=00010002)",
                m1 is not None and m1.group("abi") == "00010002",
            ))
            checks.append((
                "no Trident under QEMU (trident=0)",
                m1 is not None and m1.group("trident") == "0",
            ))
            checks.append((
                "ops 20-31 all refused UNSUPPORTED (6)",
                all(md.group(f"rc{op}") == "6" for op in range(20, 32)),
            ))
            checks.append((
                "failures=0",
                md.group("fail") == "0",
            ))
        elif m2 is not None and m3 is not None:
            # Dispatched path against a v1.4 provider, no Trident:
            # the software-branch expectation set. The v1.4 bump did
            # not change ops 0x14-0x1F, so the v1.3 expectation sets
            # below carry over verbatim; only the ABI string advanced.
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
                "cfg": "0", "cmode": "0", "win": "3", "win2": "3",
                "ds": "6", "dsget": "6", "ds0": "6", "sget": "6",
                "sset": "6", "sget2": "65535", "sres": "65535",
            }
            checks.append((
                "line-2 expectation set (window verdict 3, families refuse 6, adoption skipped)",
                all(m2.group(name) == want for name, want in expected2.items()),
            ))
            expected3 = {
                "dacset": "6", "dacget": "6", "palset": "6",
                "palget": "6", "pmget": "2", "pmset": "2",
                "pmund": "2", "pmon": "2", "rel": "0", "cmode2": "2",
                "fail": "0",
            }
            checks.append((
                "line-3 expectation set (palette get 6, power family 2, release 0, post-release mode 2)",
                all(m3.group(name) == want for name, want in expected3.items()),
            ))
        else:
            checks.append(("a result line (degrade or dispatched) reported", False))
        checks.append(("guest reached end", "VBECORQ_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbecorq] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
