"""Boot a disposable copy. Prove a missing M5451 cannot masquerade as audio."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

with tempfile.TemporaryDirectory(prefix="ferric-game-") as td:
    root = Path(td)
    image = root / "test.img"
    serial = root / "serial.log"
    batch = root / "AUTOEXEC.BAT"
    original = Path(sys.argv[1])
    assert original.stat().st_size == 1474560
    shutil.copyfile(original, image)
    launcher = root / "GAMEAUD.BAT"
    subprocess.run(["mcopy", "-i", str(image), "::/GAMEAUD.BAT", str(launcher)], check=True)
    game_lines = launcher.read_text(encoding="ascii").splitlines()
    # FreeCOM's CALL does not propagate the command's redirection to
    # all commands in the child batch. Instrument the disposable copy.
    serial_prefixes = ("A:\\JLOAD.EXE ", "A:\\HDPMI32I.EXE ", "A:\\AUDPROBE.COM ", "ECHO GAMEAUD:")
    traced = [line + " > COM1" if line.startswith(serial_prefixes) else line
              for line in game_lines]
    if sum(a != b for a, b in zip(game_lines, traced)) != 8:
        raise SystemExit("unexpected launch script; trace no longer covers it")
    launcher.write_bytes(("\r\n".join(traced) + "\r\n").encode("ascii"))
    subprocess.run(["mcopy", "-o", "-i", str(image), str(launcher), "::/GAMEAUD.BAT"], check=True)
    batch.write_bytes(
        b"@ECHO OFF\r\nECHO GAMEAUD-BOOT > COM1\r\n"
        b"CALL A:\\GAMEAUD.BAT\r\n"
        b"CALL A:\\GAMEAUD.BAT\r\nECHO GAMEAUD-SMOKE-DONE > COM1\r\n"
    )
    subprocess.run(["mcopy", "-o", "-i", str(image), str(batch), "::/AUTOEXEC.BAT"], check=True)
    with subprocess.Popen([
        "qemu-system-i386", "-machine", "pc", "-cpu", "pentium3",
        "-accel", "tcg", "-m", "64", "-display", "none", "-monitor", "none",
        "-nic", "none", "-no-reboot", "-boot", "a",
        "-drive", f"file={image},format=raw,if=floppy", "-serial", f"file:{serial}",
    ], stdin=subprocess.DEVNULL) as proc:
        transcript = ""
        try:
            deadline = time.monotonic() + 65
            while time.monotonic() < deadline:
                if serial.exists():
                    transcript = serial.read_text(errors="replace")
                if proc.poll() is not None or "GAMEAUD-SMOKE-DONE" in transcript:
                    break
                time.sleep(.2)
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
    print(transcript)
    for marker in ("GAMEAUD-BOOT", "GAMEAUD: 32-bit DPMI ready", "ALi M5451 (10B9:5451) not present",
                   "GAMEAUD: audio did not start", "GAMEAUD: startup already attempted",
                   "GAMEAUD-SMOKE-DONE"):
        if transcript.count(marker) != 1:
            raise SystemExit(f"missing or repeated boot evidence: {marker}")
    if "Sound Blaster Pro requested" in transcript or "RESIDENT." in transcript:
        raise SystemExit("no physical M5451, but the boot claimed audio startup")
