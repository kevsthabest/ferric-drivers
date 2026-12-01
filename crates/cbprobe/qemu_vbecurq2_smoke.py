"""ConfigureArena offset-ladder smoke: JLOAD the gate-built v1.2
VBE.JLM under QEMU std VGA and run VBECURQ2.COM.

What this proves: the ladder client runs clean end to end on the
designed degrade path - it prints its header, walks all four
ladder offsets in order (1, 2, 3, then 4 mode pages) printing one
attempt line each, falls through to the top-derived control
configuration, makes its single probe acquire there, releases the
hardware and exits with failures=0.

What it does NOT prove: anything about the cursor itself or about
which ladder offset the real Trident accepts. QEMU/SeaBIOS has no
Trident, so the HW cursor cap bit (bit 9) must stay clear at every
configuration, the full cursor sequence must never run, and the
probe acquire must be refused fail-closed (UNSUPPORTED here,
because no Trident is probed). SeaBIOS firmware fields also differ
from the DynaBook's Trident VBIOS, so per-attempt return codes are
asserted structurally - every attempt line well-formed, refusals
and acceptances both coherent - never against silicon-specific
values. The ladder's silicon verdict (which offset, if any, first
advertises the cursor cap) is the DynaBook run's to give.

The JLM installed into the base image is out/VBE-V12.JLM (the
pinned gate build), copied in under the name VBE.JLM, so what runs
is the exact artifact the silicon package stages. The base image
is the parent project's Ferric DOS PXE floppy (out/ferric-dos-pxe.img,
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
    with tempfile.TemporaryDirectory(prefix="vbecurq2-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for source, dest in (
            ("VBE-V12.JLM", "VBE.JLM"),
            ("VBECURQ2.COM", "VBECURQ2.COM"),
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
                b"VBECURQ2.COM > COM1\r\n"
                b"ECHO VBECURQ2_SMOKE_DONE > COM1\r\n",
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

        log = td_path / "vbecurq2.log"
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
                    if "VBECURQ2_SMOKE_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        header = re.compile(
            r"VBECURQ2 mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"aperture=(?P<aperture>\d+)"
        )
        attempt = re.compile(
            r"VBECURQ2 (?P<kind>try|control) offset=(?P<off>\d+) "
            r"cfg_rc=(?P<cfg>\d+)"
            r"( surfaces_cap=(?P<surf>\d+) cursor_cap=(?P<cap>\d+))?"
        )
        summary = re.compile(
            r"VBECURQ2 cfg_rc=(?P<cfg>\d+) "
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
        done = re.compile(r"VBECURQ2_DONE failures=(?P<fail>\d+)")

        m_head = None
        m_sum = None
        m_done = None
        tries = []
        controls = []
        for line in text.splitlines():
            m_head = header.search(line) or m_head
            m_sum = summary.search(line) or m_sum
            m_done = done.search(line) or m_done
            m_att = attempt.search(line)
            if m_att is not None:
                if m_att.group("kind") == "try":
                    tries.append(m_att)
                else:
                    controls.append(m_att)

        checks = [
            ("VBECURQ2 header line reported", m_head is not None),
            ("VBECURQ2 summary line reported", m_sum is not None),
            ("VBECURQ2 DONE line reported", m_done is not None),
        ]
        if m_head is not None:
            checks.append((
                "RGB565 mode (red_shift=11)",
                m_head.group("rs") == "11",
            ))
            checks.append((
                "ABI 1.2+ provider",
                m_head.group("abi") >= "00010002",
            ))
        checks.append((
            "ladder walked all four offsets in order (1-4 mode pages)",
            [t.group("off") for t in tries]
            == ["960000", "1920000", "2880000", "3840000"],
        ))
        checks.append((
            "exactly one control attempt after the ladder",
            len(controls) == 1,
        ))
        checks.append((
            "HW cursor cap bit never advertised without a Trident",
            all(
                a.group("cap") in (None, "0") for a in tries + controls
            ),
        ))
        if m_sum is not None:
            checks.append((
                "summary cursor_cap=0 (degrade path)",
                m_sum.group("cap") == "0",
            ))
            checks.append((
                "probe acquire refused fail-closed (NOT_CONFIGURED or UNSUPPORTED)",
                m_sum.group("acq") in ("2", "6"),
            ))
            checks.append((
                "cursor sequence skipped (all sequence rcs stay FFFFh)",
                all(
                    m_sum.group(name) == "65535"
                    for name in (
                        "acq2", "move", "show", "move2", "colors",
                        "hide", "show2", "rel", "acq3", "rel2",
                    )
                ),
            ))
            checks.append((
                "ReleaseHw rc=0",
                m_sum.group("release") == "0",
            ))
            checks.append((
                "summary failures=0",
                m_sum.group("fail") == "0",
            ))
        if m_done is not None:
            checks.append((
                "DONE failures=0",
                m_done.group("fail") == "0",
            ))
        checks.append(("guest reached end", "VBECURQ2_SMOKE_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbecurq2] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
