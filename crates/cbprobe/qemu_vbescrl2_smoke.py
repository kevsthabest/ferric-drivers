"""Downward-BitBlt failure discrimination smoke: JLOAD the built
VBE.JLM under QEMU std VGA (software engine — no Trident in QEMU) and
run VBESCRL2.COM, which runs three sections against the VBESCRL
coordinate oracle — 800x600x16 RGB565, the same mode again after one
full-screen FillRect, and 800x600x32 — each with a 64x64 downward
control blit and the 800x500 downward scroll-geometry blit.

On silicon (backend=2) the downward blits at 16bpp are broken; the
three sections discriminate whether the GE ignores the YNEG
direction programming (all sections fail), whether blits only work
after a FillRect has written the OPER post-fill state (section A
fails, B passes), or whether the failure is 16bpp-specific (A and B
fail, C passes). Under QEMU the software engine is clean everywhere,
so this smoke validates the client's logic and output shape: all
three section headers, all six cases with mismatches=0, and
VBESCRL2_DONE failures=0. The backend byte is reported but not
asserted (it is 1 under QEMU, 2 on the DynaBook).

The client requires RedFieldPosition 11 for the 16bpp sections
(SeaBIOS offers it as mode 0x114) and 16 for the 32bpp section, and
refuses the RGB555 variant, which the driver deliberately keeps
software-only; the smoke asserts the printed section headers carry
those red_shift values.

The base image is the parent project's Ferric DOS PXE floppy
(out/ferric-dos-pxe.img, built by the parent image pipeline — this
repo does not build it). The VBE.JLM inside is replaced with the
artifact under test from out/VBE.JLM, so what is qualified is the
pinned driver build, not whatever the image was built with.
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
    with tempfile.TemporaryDirectory(prefix="vbescrl2-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for artifact in ("VBE.JLM", "VBESCRL2.COM"):
            subprocess.run(
                ["mcopy", "-o", "-i", str(test_img), str(root / "out" / artifact), "::/" + artifact],
                check=True,
            )
        for filename, before, after in (
            ("CONFIG.SYS", b"MENUDEFAULT=0,3", b"MENUDEFAULT=2,1"),
            (
                "AUTOEXEC.BAT",
                b"MTEST.COM STATUS\r\n",
                b"MTEST.COM STATUS\r\n"
                b"JLOAD.EXE VBE.JLM > COM1\r\n"
                b"VBESCRL2.COM > COM1\r\n"
                b"ECHO VBESCRL2_END > COM1\r\n",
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

        log = td_path / "vbescrl2.log"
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
                    if "VBESCRL2_END" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        sections = {
            m.group("sec"): (m.group("mode"), m.group("rs"), m.group("be"))
            for m in re.finditer(
                r"VBESCRL2 section=(?P<sec>[ABC]) mode=(?P<mode>[0-9A-Fa-f]+)"
                r" red_shift=(?P<rs>\d+) backend=(?P<be>\d+)",
                text,
            )
        }
        section_failures = re.findall(r"VBESCRL2 section=[ABC] failed:", text)
        cases = {
            f"{m.group('sec')}.{m.group('n')}": int(m.group("mism"))
            for m in re.finditer(
                r"VBESCRL2 case=(?P<sec>[ABC])\.(?P<n>\d+) mismatches=(?P<mism>\d+)",
                text,
            )
        }
        done = re.search(r"VBESCRL2_DONE failures=(?P<failures>\d+)", text)
        expected_cases = ["A.1", "A.2", "B.1", "B.2", "C.1", "C.2"]

        checks = [
            (
                "all 3 section headers reported",
                sorted(sections) == ["A", "B", "C"],
            ),
            (
                "16bpp sections selected RGB565 (red_shift=11)",
                sections.get("A", (None, None, None))[1] == "11"
                and sections.get("B", (None, None, None))[1] == "11",
            ),
            (
                "32bpp section selected red_shift=16",
                sections.get("C", (None, None, None))[1] == "16",
            ),
            ("no section configuration failures", not section_failures),
            (
                "all 6 cases reported",
                sorted(cases) == expected_cases,
            ),
            (
                "every case mismatches=0",
                len(cases) == 6 and all(v == 0 for v in cases.values()),
            ),
            (
                "VBESCRL2_DONE failures=0",
                done is not None and done.group("failures") == "0",
            ),
            ("guest reached end", "VBESCRL2_END" in text),
        ]
        ok = True
        for name, passed in checks:
            print(f"[vbescrl2] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
