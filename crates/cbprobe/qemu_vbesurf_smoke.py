"""Surface-ops (v1.1, ops 8-12) smoke: JLOAD the built VBE.JLM under
QEMU std VGA (software engine — no Trident in QEMU) and run
VBESURF.COM, which drives the dispatched surface path end to end:
ConfigureArena (firmware-verbatim attempt refused fail-closed, then
the derived region accepted), CreateSurface, UploadSurface,
BlitSurface with LFB readback and untouched sentinels, and
STALE_HANDLE for both a forged handle and the destroyed handle.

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
    with tempfile.TemporaryDirectory(prefix="vbesurf-") as td:
        td_path = Path(td)
        test_img = td_path / "floppy.img"
        shutil.copy2(base_img, test_img)

        for artifact in ("VBE.JLM", "VBESURF.COM"):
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
                b"VBESURF.COM > COM1\r\n"
                b"ECHO VBESURF_DONE > COM1\r\n",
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

        log = td_path / "vbesurf.log"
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
                    if "VBESURF_DONE" in text:
                        break
                time.sleep(0.25)
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

        line1 = re.compile(
            r"VBESURF mode=(?P<mode>[0-9A-F]+) "
            r"red_shift=(?P<rs>\d+) "
            r"backend=(?P<backend>\d+) "
            r"abi=(?P<abi>[0-9A-F]+) "
            r"fw_off=(?P<fw_off>\d+) "
            r"fw_kib=(?P<fw_kib>\d+) "
            r"fw_pages=(?P<fw_pages>\d+) "
            r"aperture=(?P<aperture>\d+)"
        )
        line2 = re.compile(
            r"VBESURF cfg_fw_rc=(?P<cfg_fw>\d+) "
            r"cfg_rc=(?P<cfg>\d+) "
            r"surfaces_cap=(?P<cap>\d+) "
            r"create_rc=(?P<create>\d+) "
            r"handle_ok=(?P<handle>\d+) "
            r"upload_rc=(?P<upload>\d+) "
            r"blit_rc=(?P<blit>\d+) "
            r"mismatches=(?P<mism>\d+) "
            r"stale_rc=(?P<stale>\d+) "
            r"destroy_rc=(?P<destroy>\d+) "
            r"reuse_rc=(?P<reuse>\d+) "
            r"release_rc=(?P<release>\d+) "
            r"failures=(?P<fail>\d+)"
        )
        m1 = m2 = None
        for line in text.splitlines():
            m1 = line1.search(line) or m1
            m2 = line2.search(line) or m2

        checks = [
            ("VBESURF field line reported", m1 is not None),
            ("VBESURF result line reported", m2 is not None),
        ]
        if m1 is not None:
            checks.append((
                "RGB565 mode (red_shift=11)",
                m1.group("rs") == "11",
            ))
            checks.append((
                "ABI 1.1+ provider",
                m1.group("abi") >= "00010001",
            ))
        if m2 is not None:
            checks.append((
                "firmware-verbatim ConfigureArena refused (rc=3, fail-closed)",
                m2.group("cfg_fw") == "3",
            ))
            checks.append((
                "derived ConfigureArena accepted (rc=0)",
                m2.group("cfg") == "0",
            ))
            checks.append((
                "surfaces cap advertised after configure",
                m2.group("cap") == "1",
            ))
            checks.append((
                "create/upload/blit/destroy/release all rc=0, handle issued",
                m2.group("create") == "0"
                and m2.group("handle") == "1"
                and m2.group("upload") == "0"
                and m2.group("blit") == "0"
                and m2.group("destroy") == "0"
                and m2.group("release") == "0",
            ))
            checks.append((
                "readback pixel-exact, sentinels untouched (mismatches=0)",
                m2.group("mism") == "0",
            ))
            checks.append((
                "forged and destroyed handles refused STALE_HANDLE (9)",
                m2.group("stale") == "9" and m2.group("reuse") == "9",
            ))
            checks.append((
                "failures=0",
                m2.group("fail") == "0",
            ))
        checks.append(("guest reached end", "VBESURF_DONE" in text))
        ok = True
        for name, passed in checks:
            print(f"[vbesurf] {'PASS' if passed else 'FAIL'}: {name}")
            ok = ok and passed
        if not ok:
            print(text[-2000:])
        return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
