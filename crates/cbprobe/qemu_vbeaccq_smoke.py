"""Phase 5 drawing-families leg (VBEACCQ) smoke: JLOAD the
locally built v1.4 VBE.JLM under QEMU std VGA and run
VBEACCQ.COM.

The JLM here is the LOCAL build from this branch (out/VBE.JLM):
no gate-built v1.4 artifact exists yet, so this smoke pins the
local build's bytes (its sha256 is recorded in PLAN.md's
Phase 5 record) and the pin moves to the gate artifact when
the gate build runs, exactly as the Phase 4 leg smokes' pins
did. QEMU has no Trident, so the run exercises the software
engine end to end: every ROP3 fill and blit pixel-compared
against the client's own truth-table evaluation, the
pattern-operand probe reading all-ones (the software engine
computes with the ABI's defined operand), pattern fill opaque
and transparent at the origin-anchored offset, the flag and
rop-field refusals, the DrawLine proofs, and the diagonal
refusal. The cap bits stay dark (shipped build, flags off).
What QEMU cannot prove - the GE's ROP3 pass-through, its
pattern anchoring and operand source, i.e. cap bits 15/16/17 -
is the DynaBook silicon leg's business, not this smoke's.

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
# Local build from this branch until a gate artifact exists.
PINNED_JLM = "VBE.JLM"


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    base_img = root / "out" / "ferric-dos-pxe.img"
    with tempfile.TemporaryDirectory(prefix="vbeaccq-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            (PINNED_JLM, "VBE.JLM"),
            ("VBEACCQ.COM", "VBEACCQ.COM"),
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
                b"VBEACCQ.COM > COM1\r\n"
                b"ECHO VBEACCQ_DONE > COM1\r\n",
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

        log = td_path / "vbeaccq.log"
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
                    if "VBEACCQ_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBEACCQ mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+) "
            r"trident=(?P<trident>\d+)"
        )
        line2 = re.compile(
            r"VBEACCQ caprop=(?P<caprop>\d+) "
            r"cappat=(?P<cappat>\d+) "
            r"capline=(?P<capline>\d+) "
            r"rf_rc=(?P<rf_rc>\d+) "
            r"rf_mm=(?P<rf_mm>\d+) "
            r"rbad=(?P<rbad>\d+) "
            r"rb_rc=(?P<rb_rc>\d+) "
            r"rb_mm=(?P<rb_mm>\d+)"
        )
        line3 = re.compile(
            r"VBEACCQ rp_rc=(?P<rp_rc>\d+) "
            r"rp_mm=(?P<rp_mm>\d+) "
            r"patval=(?P<patval>\d+) "
            r"pf_rc=(?P<pf_rc>\d+) "
            r"pf_mm=(?P<pf_mm>\d+) "
            r"pt_rc=(?P<pt_rc>\d+) "
            r"pt_mm=(?P<pt_mm>\d+) "
            r"pfbad=(?P<pfbad>\d+)"
        )
        line4 = re.compile(
            r"VBEACCQ lh=(?P<lh>\d+) "
            r"lv=(?P<lv>\d+) "
            r"lp=(?P<lp>\d+) "
            r"lr=(?P<lr>\d+) "
            r"ld=(?P<ld>\d+) "
            r"l_mm=(?P<l_mm>\d+) "
            r"rel=(?P<rel>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = m3 = m4 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2
            m3 = line3.search(line) or m3
            m4 = line4.search(line) or m4

        checks = [("VBEACCQ field line reported", m1 is not None)]
        checks.append((
            "v1.4 provider (abi=00010004)",
            m1 is not None and m1.group("abi") == "00010004",
        ))
        checks.append((
            "no Trident under QEMU (trident=0, backend=1 software)",
            m1 is not None and m1.group("trident") == "0" and m1.group("backend") == "1",
        ))
        checks.append((
            "RGB565 mode (red_shift=11)",
            m1 is not None and m1.group("rs") == "11",
        ))
        expected2 = {
            "caprop": "1", "cappat": "0", "capline": "1",
            "rf_rc": "0", "rf_mm": "0", "rbad": "6",
            "rb_rc": "0", "rb_mm": "0",
        }
        checks.append((
            "line-2 ROP3 profile (rop3+line caps lit, pattern dark, fills+blits pixel-exact, bad field refused 6)",
            m2 is not None
            and all(m2.group(name) == want for name, want in expected2.items()),
        ))
        expected3 = {
            "rp_rc": "0", "rp_mm": "0", "patval": "65535",
            "pf_rc": "0", "pf_mm": "0", "pt_rc": "0", "pt_mm": "0",
            "pfbad": "4",
        }
        checks.append((
            "line-3 pattern profile (operand all-ones, opaque+transparent exact, bad flags refused 4)",
            m3 is not None
            and all(m3.group(name) == want for name, want in expected3.items()),
        ))
        expected4 = {
            "lh": "0", "lv": "0", "lp": "0", "lr": "0", "ld": "4",
            "l_mm": "0", "rel": "0", "fail": "0",
        }
        checks.append((
            "line-4 line profile (axis lines exact, diagonal refused 4, no failures)",
            m4 is not None
            and all(m4.group(name) == want for name, want in expected4.items()),
        ))
        checks.append(("guest reached end", "VBEACCQ_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbeaccq] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
