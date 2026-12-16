"""Run the packaged host CLI against self-authored SoundFonts."""
from pathlib import Path
import runpy
import subprocess
import struct
import sys
import tempfile

root = Path(__file__).resolve().parents[2]
fixture = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))["soundfont_fixture"]
tool = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    font = base / "test.sf2"
    bank = base / "test.asb"

    def inspect(blob, result, *markers):
        font.write_bytes(blob)
        p = subprocess.run([tool, "--inspect", font], cwd=base, capture_output=True, text=True)
        assert p.returncode == result, (p.returncode, p.stdout, p.stderr)
        for marker in markers:
            assert marker in (p.stdout + p.stderr), (marker, p.stdout, p.stderr)
        assert set(base.iterdir()) == {font}
        assert font.read_bytes() == blob

    inspect(fixture(), 0, "Flattened regions: 1", "Projected ASB: 1116 bytes",
            "24 MiB mode: PASS", "32 MiB mode: PASS")
    subprocess.run([tool, font, bank], check=True)
    assert bank.stat().st_size == 1116
    bank.unlink()
    inspect(fixture(129), 1, "Flattened regions: 129", "Largest preset: 129 regions",
            "Projected ASB: 35932 bytes", "preset region limit (128)")
    inspect(fixture(128, 32), 0, "Flattened regions: 4096", "Largest preset: 128 regions",
            "24 MiB mode: PASS", "32 MiB mode: PASS")
    subprocess.run([tool, font, bank], check=True)
    bank.unlink()
    inspect(fixture(128, 33), 1, "Flattened regions: 4224", "Largest preset: 128 regions",
            "24 MiB mode: REFUSED: bank region limit (4096)",
            "32 MiB mode: REFUSED: bank region limit (4096)")
    # Pad with an unknown RIFF chunk, leaving all actual samples identical.
    # The host parser can prepare the bank; DOS still caps input file bytes.
    tiny = fixture()
    padding = bytes(24 * 1024 * 1024)
    body = tiny[8:] + b"JUNK" + struct.pack("<I", len(padding)) + padding
    inspect(b"RIFF" + struct.pack("<I", len(body)) + body, 0,
            "Projected ASB: 1116 bytes", "24 MiB mode: REFUSED: input file byte limit",
            "32 MiB mode: PASS")
    inspect(b"not an sf2", 1, "TinySoundFont could not parse")
