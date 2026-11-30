"""CPU framebuffer benchmark smoke using fresh Ferric image and QEMU std VGA."""
import shutil
import subprocess
import tempfile
import time
from pathlib import Path


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    base_img = root / "out" / "ferric-dos-pxe.img"
    with tempfile.TemporaryDirectory(prefix="vbebench-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        subprocess.run(
            ["mcopy", "-o", "-i", str(test_img), str(root / "out" / "VBEBENCH.COM"), "::/VBEBENCH.COM"],
            check=True,
        )
        for filename, before, after in (
            ("CONFIG.SYS", b"MENUDEFAULT=0,3", b"MENUDEFAULT=2,1"),
            (
                "AUTOEXEC.BAT",
                b"MTEST.COM STATUS\r\n",
                b"MTEST.COM STATUS\r\n"
                b"VBEBENCH.COM 640 > COM1\r\n"
                b"VBEBENCH.COM 800 > COM1\r\n"
                b"VBEBENCH.COM 1024 > COM1\r\n"
                b"VBEBENCH.COM 640 /U > COM1\r\n"
                b"VBEBENCH.COM 800 /U /S > COM1\r\n"
                b"VBEBENCH.COM 1024 /U > COM1\r\n"
                b"ECHO VBEBENCH_DONE > COM1\r\n",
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

        log = td_path / "vbectl.log"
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
                    if "VBEBENCH_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        checks = [
            (f"{w}x{h} full visible readback", any(
                f"VBEBENCH mode={w}x{h}x" in line and "mismatches=00000000" in line and "errors=0" in line
                for line in text.splitlines()
            )) for w, h in ((640,480),(800,600),(1024,768))
        ]
        checks.extend((f"{mode} upload readback", any(
            f"VBEBENCH UPLOAD mode={mode}" in line and "mismatches=00000000" in line and "errors=0" in line
            for line in text.splitlines()
        )) for mode in ("640x480x", "800x600x16", "1024x768x"))
        checks.append(("guest reached end", "VBEBENCH_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbebench] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-1500:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
