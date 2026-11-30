"""Negotiated-upload (op 7) smoke: JLOAD the built VBE.JLM under QEMU
std VGA (software engine — no Trident in QEMU) and run VBEUPTST.COM,
which exercises the upload opcode against whatever backend the
provider reports, including a rejected-upload case that must leave
VRAM untouched.

A dedicated client exists because VBEBENCH /G — the other op 7
exercise — is Trident-gated by design: its bench_preflight requires
the caps PCI dword to be 0x88201023, so it can never run against the
software engine. VBEUPTST instead requires only VBE_CAP_UPLOAD and
fails loudly when the provider does not advertise it, so a skip can
never read as a pass.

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
    with tempfile.TemporaryDirectory(prefix="vbeupload-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for artifact in ("VBE.JLM", "VBEUPTST.COM"):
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
                b"VBEUPTST.COM > COM1\r\n"
                b"ECHO VBEUPLOAD_DONE > COM1\r\n",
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

        log = td_path / "vbeupload.log"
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
                    if "VBEUPLOAD_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        summary = re.compile(
            r"VBEUPTST mode=800x600x16 "
            r"backend=(?P<backend>\d+) "
            r"upload_verified=(?P<upload>\d+) "
            r"mismatches=(?P<mism>\d+) "
            r"errors=(?P<err>\d+)"
        )
        m = None
        for line in text.splitlines():
            m = summary.search(line) or m

        checks = [
            ("VBEUPTST summary reported", m is not None),
        ]
        if m is not None:
            checks.append((
                "upload_verified=1 (op 7 exercised, not skipped)",
                m.group("upload") == "1",
            ))
            checks.append((
                "mismatches=0, errors=0",
                m.group("mism") == "0" and m.group("err") == "0",
            ))
        checks.append(("guest reached end", "VBEUPLOAD_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbeupload] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
