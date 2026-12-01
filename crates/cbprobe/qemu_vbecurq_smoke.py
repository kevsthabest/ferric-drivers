"""Hardware-cursor ops (v1.2, ops 0x0D-0x13) smoke: JLOAD the
gate-built v1.2 VBE.JLM under QEMU std VGA and run VBECURQ.COM.

QEMU has no Trident, so this smoke qualifies the designed
fail-closed path, not the cursor itself: VBECURQ must configure the
arena, read the caps with the HW cursor bit (bit 9) clear, make one
probe acquire, be refused with UNSUPPORTED (6) - no Trident is
probed - skip the sequence (every other cursor rc stays at the
FFFFh "not run" sentinel), release the hardware and exit with
failures=0. The cursor sequence itself is qualified on DynaBook
silicon, where the cap bit is set and the operator watches the
cursor appear, move, recolour, hide and return.

The JLM installed into the base image is out/VBE-V12.JLM (the
pinned gate build), copied in under the name VBE.JLM, so what runs
is the exact artifact the silicon package stages. The base image is
the parent project's Ferric DOS PXE floppy (out/ferric-dos-pxe.img,
built by the parent image pipeline - this repo does not build it).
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
    with tempfile.TemporaryDirectory(prefix="vbecurq-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            ("VBE-V12.JLM", "VBE.JLM"),
            ("VBECURQ.COM", "VBECURQ.COM"),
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
                b"VBECURQ.COM > COM1\r\n"
                b"ECHO VBECURQ_DONE > COM1\r\n",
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

        log = td_path / "vbecurq.log"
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
                    if "VBECURQ_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBECURQ mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+)"
        )
        line2 = re.compile(
            r"VBECURQ cfg_rc=(?P<cfg>\d+) "
            r"cursor_cap=(?P<cap>\d+) "
            r"acq_rc=(?P<acq>\d+) "
            r"acq2_rc=(?P<acq2>\d+) "
            r"move_rc=(?P<move>\d+) "
            r"show_rc=(?P<show>\d+) "
            r"move2_rc=(?P<move2>\d+) "
            r"colors_rc=(?P<colors>\d+) "
            r"hide_rc=(?P<hide>\d+) "
            r"show2_rc=(?P<show2>\d+) "
            r"rel_rc=(?P<rel>\d+) "
            r"acq3_rc=(?P<acq3>\d+) "
            r"rel2_rc=(?P<rel2>\d+) "
            r"release_rc=(?P<release>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2

        checks = [
            ("VBECURQ field line reported", m1 is not None),
            ("VBECURQ result line reported", m2 is not None),
        ]
        if m1 is not None:
            checks.append((
                "RGB565 mode (red_shift=11)",
                m1.group("rs") == "11",
            ))
            checks.append((
                "ABI 1.2+ provider",
                m1.group("abi") >= "00010002",
            ))
        if m2 is not None:
            checks.append((
                "derived ConfigureArena accepted (rc=0)",
                m2.group("cfg") == "0",
            ))
            checks.append((
                "HW cursor cap bit clear without a Trident",
                m2.group("cap") == "0",
            ))
            checks.append((
                "probe acquire refused UNSUPPORTED (6), fail-closed",
                m2.group("acq") == "6",
            ))
            checks.append((
                "cursor sequence skipped (all other cursor rcs stay FFFFh)",
                all(
                    m2.group(name) == "65535"
                    for name in (
                        "acq2", "move", "show", "move2", "colors",
                        "hide", "show2", "rel", "acq3", "rel2",
                    )
                ),
            ))
            checks.append((
                "ReleaseHw rc=0",
                m2.group("release") == "0",
            ))
            checks.append((
                "failures=0",
                m2.group("fail") == "0",
            ))
        checks.append(("guest reached end", "VBECURQ_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbecurq] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
