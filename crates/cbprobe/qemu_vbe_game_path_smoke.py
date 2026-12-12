"""Exercise native banked VBE and BIOS/DPMI 16-bpp LFB with no Ferric core.

Pass a disposable FreeDOS FAT12 fixture containing KERNEL.SYS, COMMAND.COM,
JEMMEX.EXE and JLOAD.EXE plus the Dockerfile-pinned HDPMI32i executable.
Build out/VBECTL.COM, out/VBEMODE.COM and out/VBE.JLM first. Never modifies the source image.
"""
import argparse
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

MARKER = "VBE_GAME_PATH_DONE"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("hdpmi", type=Path)
    args = parser.parse_args()

    out = Path(__file__).resolve().parents[2] / "out"
    with tempfile.TemporaryDirectory(prefix="vbe-game-path-") as tmp:
        work = Path(tmp)
        disk = work / "floppy.img"
        shutil.copyfile(args.base, disk)
        config = work / "CONFIG.SYS"
        config.write_bytes(
            b"DEVICE=JEMMEX.EXE NOEMS D=64\r\nFILES=20\r\nBUFFERS=10\r\n"
            b"SHELL=COMMAND.COM /P\r\n"
        )
        batch = work / "AUTOEXEC.BAT"
        batch.write_bytes(
            b"@ECHO OFF\r\nECHO VBE_GAME_BIOS_ONLY > COM1\r\n"
            b"VBEMODE > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"VBEMODE 0114 L > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"VBECTL 800 /S /B /Q > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"HDPMI32I -r > COM1\r\n"
            b"VBECTL 800 /S /Q > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"JLOAD VBE.JLM > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"ECHO VBE_GAME_IDLE_PROVIDER > COM1\r\n"
            b"VBECTL 640 /S /Q > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"JLOAD -u VBE.JLM > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"ECHO VBE_GAME_AFTER_UNLOAD > COM1\r\n"
            b"VBECTL 1024 /S /Q > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"VBECTL 800 /Q > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"VBECTL 800 /S /M /Q > COM1\r\nIF ERRORLEVEL 1 GOTO BAD\r\n"
            b"ECHO VBE_GAME_PATH_OK > COM1\r\nGOTO FINISH\r\n"
            b":BAD\r\nECHO VBE_GAME_PATH_BAD > COM1\r\n"
            b":FINISH\r\nECHO VBE_GAME_PATH_DONE > COM1\r\n"
        )
        for source, name in (
            (config, "CONFIG.SYS"), (batch, "AUTOEXEC.BAT"),
            (args.hdpmi, "HDPMI32I.EXE"), (out / "VBECTL.COM", "VBECTL.COM"),
            (out / "VBE.JLM", "VBE.JLM"), (out / "VBEMODE.COM", "VBEMODE.COM"),
        ):
            subprocess.run(
                ["mcopy", "-o", "-i", str(disk), str(source), "::/" + name],
                check=True,
            )

        log = work / "serial.txt"
        with subprocess.Popen(
            ["qemu-system-i386", "-machine", "pc", "-cpu", "pentium3", "-vga", "std",
             "-m", "64", "-accel", "tcg", "-display", "none", "-no-reboot", "-nic", "none",
             "-boot", "a", "-serial", f"file:{log}",
             "-drive", f"file={disk},format=raw,if=floppy"],
            stdout=subprocess.DEVNULL,
        ) as proc:
            text = ""
            try:
                deadline = time.monotonic() + 65
                while time.monotonic() < deadline:
                    if log.exists():
                        text = log.read_text(errors="replace")
                    if MARKER in text or proc.poll() is not None:
                        break
                    time.sleep(0.15)
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()

        print(text, end="")
        passes = re.findall(
            r"^VBECTL: PASS mode=0x[0-9A-F]+ (\d+x\d+x\d+) .* px0=(0x[0-9A-F]{8}) bar=(0x[0-9A-F]{8})$",
            text, re.MULTILINE,
        )
        expected = [(mode, "0xFFFFFFFF", "0x0000F800")
                    for mode in ("800x600x16", "640x480x16", "1024x768x16")]
        expected.append(("800x600x32", "0x00FFFFFF", "0x00FF0000"))
        markers = ["VBE_GAME_BIOS_ONLY", "VBE_GAME_IDLE_PROVIDER", "VBE_GAME_AFTER_UNLOAD",
                   "VBE_GAME_PATH_OK", MARKER]
        offsets = [text.find(marker) for marker in markers]
        return int(
            passes != expected
            or not all(f"800x600x{depth} bpp" in text for depth in (8, 16, 32))
            or text.count("VBEMODE: exact BIOS mode and text restore PASS") != 1
            or not re.search(r"^VBECTL: MAP ONLY mode=0x[0-9A-F]+ 800x600x16 ", text, re.MULTILINE)
            or text.count("VBECTL: BANKED window A two-window readback PASS") != 1
            or any(offset < 0 for offset in offsets)
            or offsets != sorted(offsets)
            or "VBE_GAME_PATH_BAD" in text
        )


if __name__ == "__main__":
    raise SystemExit(main())
