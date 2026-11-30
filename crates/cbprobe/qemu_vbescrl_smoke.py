"""Screen-to-screen BitBlt scroll-geometry smoke: JLOAD the built
VBE.JLM under QEMU std VGA (software engine — no Trident in QEMU) and
run VBESCRL.COM, which pixel-proves four BitBlt cases against a
coordinate oracle: a VBEBENCH-geometry control plus the wide,
vertically overlapping blits a scroller issues (800 wide, 200-500
rows), which VBEBENCH's 64x64 overlap cases never covered.

Under QEMU this validates the client's logic and the software
engine's blit path; the Trident hardware engine gets the same client
on the DynaBook, where it must report backend=2 with failures=0.

The client only accepts the RGB565 800x600x16 mode (SeaBIOS offers
it as mode 0x114, red_shift=11) and refuses the RGB555 variant,
which the driver deliberately keeps software-only; the smoke
asserts the printed mode line says red_shift=11.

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
    with tempfile.TemporaryDirectory(prefix="vbescrl-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for artifact in ("VBE.JLM", "VBESCRL.COM"):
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
                b"VBESCRL.COM > COM1\r\n"
                b"ECHO VBESCRL_END > COM1\r\n",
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

        log = td_path / "vbescrl.log"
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
            deadline = time.time() + 300.0
            text = ""
            while time.time() < deadline:
                if log.exists():
                    text = log.read_text(errors="replace")
                    if "VBESCRL_END" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        mode_line = re.search(
            r"VBESCRL: mode=(?P<mode>[0-9A-Fa-f]+) red_shift=(?P<rs>\d+)", text
        )
        backend = re.search(r"VBESCRL: backend=(?P<backend>\d+)", text)
        cases = {
            int(m.group("case")): int(m.group("mism"))
            for m in re.finditer(
                r"VBESCRL case=(?P<case>\d+) mismatches=(?P<mism>\d+)", text
            )
        }
        done = re.search(r"VBESCRL_DONE failures=(?P<failures>\d+)", text)

        checks = [
            ("mode line reported", mode_line is not None),
            (
                "RGB565 mode selected (red_shift=11)",
                mode_line is not None and mode_line.group("rs") == "11",
            ),
            ("backend reported", backend is not None),
            ("all 4 cases reported", sorted(cases) == [1, 2, 3, 4]),
            (
                "every case mismatches=0",
                len(cases) == 4 and all(v == 0 for v in cases.values()),
            ),
            (
                "VBESCRL_DONE failures=0",
                done is not None and done.group("failures") == "0",
            ),
            ("guest reached end", "VBESCRL_END" in text),
        ]
        ok = True
        for name, passed in checks:
            print(f"[vbescrl] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
