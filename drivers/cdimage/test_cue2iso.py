#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Create a synthetic mixed-mode disc; optionally exercise the built converter."""
import argparse
import pathlib
import subprocess
import tempfile

SECTOR = 2048
RAW = 2352
PAYLOAD = b"Ferric mounted CD data\r\n"


def both(n, size):
    return n.to_bytes(size, "little") + n.to_bytes(size, "big")


def directory_record(name, extent, length, directory=False):
    rec = bytearray(33 + len(name) + (len(name) % 2 == 0))
    rec[0] = len(rec)
    rec[2:10] = both(extent, 4)
    rec[10:18] = both(length, 4)
    rec[18:25] = bytes((126, 12, 15, 0, 0, 0, 0))
    rec[25] = 2 if directory else 0
    rec[28:32] = both(1, 2)
    rec[32] = len(name)
    rec[33:33+len(name)] = name
    return bytes(rec)


def fixture(directory):
    blocks = [bytearray(SECTOR) for _ in range(25)]
    pvd = blocks[16]
    pvd[:7] = b"\x01CD001\x01"
    pvd[8:80] = b" " * 72
    pvd[40:46] = b"FERRIC"
    pvd[80:88] = both(len(blocks), 4)
    pvd[120:132] = both(1, 2) * 2 + both(SECTOR, 2)
    pvd[132:140] = both(10, 4)
    pvd[140:144] = (18).to_bytes(4, "little")
    pvd[148:152] = (19).to_bytes(4, "big")
    root = directory_record(b"\0", 20, SECTOR, True)
    pvd[156:156+len(root)] = root
    pvd[881] = 1
    blocks[17][:7] = b"\xffCD001\x01"
    blocks[18][:10] = b"\1\0\x14\0\0\0\1\0\0\0"
    blocks[19][:10] = b"\1\0\0\0\0\x14\0\1\0\0"
    listing = root + directory_record(b"\1", 20, SECTOR, True)
    listing += directory_record(b"MARKER.TXT;1", 21, len(PAYLOAD))
    blocks[20][:len(listing)] = listing
    blocks[21][:len(PAYLOAD)] = PAYLOAD
    expected = b"".join(blocks)
    raw = b"".join(bytes(16) + block + bytes(RAW - SECTOR - 16) for block in blocks)
    raw += b"\xa5" * (RAW * 4)
    (directory / "GAME.BIN").write_bytes(raw)
    (directory / "GAME.CUE").write_text(
        'FILE "game.bin" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n'
        '  TRACK 02 AUDIO\n    INDEX 01 00:00:25\n', encoding="ascii"
    )
    return expected


def check(exe, directory):
    expected = fixture(directory)
    run = lambda *args: subprocess.run([exe, *args], cwd=directory, check=False)
    assert run("GAME.CUE", "GAME.BIN", "OUT.ISO").returncode == 0
    out = directory / "OUT.ISO"
    assert out.read_bytes() == expected
    assert run("GAME.CUE", "GAME.BIN", "OUT.ISO").returncode != 0
    assert out.read_bytes() == expected
    raw = directory / "GAME.BIN"
    (directory / "OTHER.BIN").write_bytes(raw.read_bytes())
    assert run("GAME.CUE", "OTHER.BIN", "BAD.ISO").returncode != 0
    assert not (directory / "BAD.ISO").exists()
    raw.write_bytes(raw.read_bytes()[:-1])
    assert run("GAME.CUE", "GAME.BIN", "BAD.ISO").returncode != 0
    assert not (directory / "BAD.ISO").exists()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--fixture-dir", type=pathlib.Path)
    parser.add_argument("--exe", type=pathlib.Path)
    args = parser.parse_args()
    if args.fixture_dir:
        args.fixture_dir.mkdir(parents=True, exist_ok=True)
        (args.fixture_dir / "EXPECTED.ISO").write_bytes(fixture(args.fixture_dir))
    elif args.exe:
        with tempfile.TemporaryDirectory() as tmp:
            check(args.exe.resolve(), pathlib.Path(tmp))
        print("CUE2ISO mixed-mode export and refusal tests: pass")
    else:
        parser.error("provide --fixture-dir or --exe")
