#!/usr/bin/env python3
"""Disposable two-partition FAT media for DOS drive-letter rehearsal."""
import argparse
import binascii
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import uuid

SECTOR = 512
VOLUMES = ((1, 2048, 32768, 16, b"FERRIC-FAT16-FIRST-SLOT\r\n"),
           (4, 34816, 98304, 32, b"FERRIC-FAT32-FOURTH-SLOT\r\n"))
BASIC = uuid.UUID("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7").bytes_le
DISK_GUID = uuid.UUID("17de7042-0c36-4e6c-9d29-ce092f0eafee").bytes_le


def make_image(output, style):
    mbr = bytearray(SECTOR)
    mbr[510:] = b"\x55\xaa"
    table = bytearray(16384)
    last_usable = VOLUMES[-1][1] + VOLUMES[-1][2] - 1
    last = last_usable + 33
    if style == "gpt":
        mbr[450] = 0xee
        struct.pack_into("<II", mbr, 454, 1, last)
    for index, start, count, kind, _ in VOLUMES:
        if style == "mbr":
            row = 446 + (index - 1) * 16
            mbr[row + 4] = 0x06 if kind == 16 else 0x0c
            struct.pack_into("<II", mbr, row + 8, start, count)
        else:
            row = (index - 1) * 128
            struct.pack_into("<16s16sQQ", table, row, BASIC,
                             uuid.UUID(int=index).bytes_le, start, start + count - 1)

    def header(here, other, entries):
        h = bytearray(SECTOR)
        struct.pack_into("<8sIIIIQQQQ16sQIII", h, 0, b"EFI PART", 0x10000, 92, 0, 0,
                         here, other, 34, last_usable, DISK_GUID,
                         entries, 128, 128, binascii.crc32(table))
        struct.pack_into("<I", h, 16, binascii.crc32(h[:92]))
        return h

    # Exclusive creation will not open an existing image or block device.
    with tempfile.TemporaryDirectory(prefix="fat-units-") as work, output.open("xb") as out:
        out.truncate((last + 1) * SECTOR)
        out.write(mbr)
        if style == "gpt":
            out.write(header(1, last, 2))
            out.write(table)
            out.seek((last - 32) * SECTOR)
            out.write(table)
            out.write(header(last, 1, last - 32))
        for index, start, count, kind, payload in VOLUMES:
            volume = Path(work) / f"part{index}.img"
            marker = Path(work) / "PROBE.TXT"
            with volume.open("xb") as f:
                f.truncate(count * SECTOR)
            marker.write_bytes(payload)
            subprocess.run(["mkfs.fat", "-F", str(kind), "-s", "1" if kind == 32 else "2",
                            "-n", f"FATVOL{index}", str(volume)], check=True)
            subprocess.run(["mcopy", "-i", volume, marker, "::/PROBE.TXT"], check=True)
            out.seek(start * SECTOR)
            with volume.open("rb") as f:
                shutil.copyfileobj(f, out)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("output", type=Path)
    ap.add_argument("--style", choices=["mbr", "gpt"], required=True)
    args = ap.parse_args()
    make_image(args.output, args.style)
