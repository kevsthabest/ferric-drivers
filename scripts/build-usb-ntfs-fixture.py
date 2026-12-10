#!/usr/bin/env python3
"""Build disposable NTFS USB test media. Never accepts a block device."""
import argparse
import binascii
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import uuid

SECTOR = 512
START = 2048
VOLUME_BYTES = 24 * 1024 * 1024
PAYLOAD = b"Ferric standalone USB read-only NTFS fixture\r\n"
SECOND = b"NTFS partition four has a different file.\r\n"
BIG = bytes(((i * 13) ^ (i >> 3)) & 255 for i in range(5137))


def crc(data):
    return binascii.crc32(data)


def guid(value):
    return uuid.UUID(value).bytes_le


def make_image(output, style):
    volume_sectors = VOLUME_BYTES // SECTOR
    end = START + volume_sectors - 1
    second_start = end + 1
    second_end = second_start + volume_sectors - 1
    last = second_end + 33
    mbr = bytearray(SECTOR)
    mbr[510:] = b"\x55\xaa"
    mbr[450] = 0xee if style == "gpt" else 0x07
    struct.pack_into("<II", mbr, 454, *((1, last) if style == "gpt" else (START, volume_sectors)))

    if style == "mbr":
        mbr[498] = 0x07 # slot four, leaving slots two and three empty
        struct.pack_into("<II", mbr, 502, second_start, volume_sectors)

    table = bytearray(16 * 1024)
    table[:16] = guid("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7")
    table[16:32] = guid("166ada0b-a885-411d-ad38-59366104ecc2")
    struct.pack_into("<QQ", table, 32, START, end)
    table[384:400] = table[:16]
    table[400:416] = guid("6f6552de-c791-4c2e-b8cb-3670ca7b5adc")
    struct.pack_into("<QQ", table, 416, second_start, second_end)

    def header(here, other, entries):
        h = bytearray(SECTOR)
        struct.pack_into(
            "<8sIIIIQQQQ16sQIII", h, 0, b"EFI PART", 0x10000, 92, 0, 0,
            here, other, 34, second_end, guid("4d6a7bf1-85dd-4db8-93ee-28c9f7ac47e1"),
            entries, 128, 128, crc(table),
        )
        struct.pack_into("<I", h, 16, crc(h[:92]))
        return h

    with tempfile.TemporaryDirectory(prefix="usb-ntfs-") as td:
        volume = Path(td, "volume.ntfs")
        source = Path(td, "PROBE.TXT")
        # Exclusive create rejects any existing path, including devices and symlinks.
        with output.open("xb") as f:
            f.truncate((last + 1) * SECTOR)
            f.write(mbr)
            if style == "gpt":
                f.write(header(1, last, 2))
                f.write(table)
                f.seek((last - 32) * SECTOR)
                f.write(table)
                f.write(header(last, 1, last - 32))
            for offset, content in ((START, PAYLOAD), (second_start, SECOND)):
                with volume.open("xb") as blank:
                    blank.truncate(VOLUME_BYTES)
                source.write_bytes(content)
                subprocess.run(["mkntfs", "-F", "-Q", "-T", "-s", str(SECTOR),
                                "-p", str(offset), "-L", "USBNTFS", str(volume)],
                               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                subprocess.run(["ntfscp", str(volume), str(source), "/PROBE.TXT"], check=True)
                if offset == second_start:
                    source.write_bytes(BIG)
                    subprocess.run(["ntfscp", str(volume), str(source), "/BIG.BIN"], check=True)
                f.seek(offset * SECTOR)
                with volume.open("rb") as contents:
                    shutil.copyfileobj(contents, f)
                volume.unlink()

    print(f"PROBE.TXT: bytes={len(PAYLOAD)} crc32={crc(PAYLOAD):08X}")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("output", type=Path)
    ap.add_argument("--style", choices=["mbr", "gpt"], default="mbr")
    args = ap.parse_args()
    make_image(args.output, args.style)
