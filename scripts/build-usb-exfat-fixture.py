#!/usr/bin/env python3
"""Create a disposable checksummed exFAT fixture at partition slot four."""
import argparse
import binascii
from pathlib import Path
import struct
import uuid

SECTOR = 512
FIRST, COUNT, HEAP = 2048, 96, 26
MSG = b"Ferric standalone read-only exFAT\r\n"
VALID = 4813
BIG_LEN = 5137


def rotate_sum(data, width):
    result = 0
    for value in data:
        result = ((result >> 1) | ((result & 1) << (width - 1))) + value
        result &= (1 << width) - 1
    return result


def pack(out, off, form, *v):
    struct.pack_into("<" + form, out, off, *v)


def file_set(name, cluster, length, valid):
    result = bytearray(96)
    ascii_name = name.encode("utf-16le")
    result[0:2] = bytes((0x85, 2))
    pack(result, 4, "H", 0x20)
    result[32:34] = bytes((0xc0, 3))  # allocated, contiguous stream
    result[35] = len(name)
    pack(result, 36, "H", rotate_sum(name.upper().encode("utf-16le"), 16))
    pack(result, 40, "Q", valid)
    pack(result, 52, "IQ", cluster, length)
    result[64] = 0xc1
    result[66:66 + len(ascii_name)] = ascii_name
    pack(result, 2, "H", rotate_sum(result[:2] + result[4:], 16))
    return result


def volume():
    d = bytearray(COUNT * SECTOR)
    d[:11] = b"\xeb\x76\x90EXFAT   "
    pack(d, 64, "QQIIIII", FIRST, COUNT, 24, 2, HEAP, COUNT - HEAP, 4)
    pack(d, 100, "IH", 0x66726578, 0x100)
    d[108:113] = bytes((9, 0, 1, 0x80, 0xff))
    d[510:512] = b"\x55\xaa"
    for sector in range(1, 9):
        d[(sector + 1) * SECTOR - 2:(sector + 1) * SECTOR] = b"\x55\xaa"
    checksum = rotate_sum((b for i, b in enumerate(d[:11 * SECTOR]) if i not in (106, 107, 112)), 32)
    d[11 * SECTOR:12 * SECTOR] = struct.pack("<I", checksum) * 128
    d[12 * SECTOR:24 * SECTOR] = d[:12 * SECTOR]

    def offset(cluster):
        return (HEAP + cluster - 2) * SECTOR

    pack(d, 24 * SECTOR, "IIIII", 0xfffffff8, 0xffffffff, 0xffffffff, 0xffffffff, 0xffffffff)
    d[offset(2):offset(2) + 2] = bytes((0xff, 0x7f))  # clusters 2..16
    upcase = struct.pack("<" + "H" * 30, 0xffff, 0x0061,
                         *range(0x0041, 0x005b), 0xffff, 0xff85)
    d[offset(3):offset(3) + len(upcase)] = upcase
    root = offset(4)
    d[root] = 0x81
    pack(d, root + 20, "IQ", 2, (COUNT - HEAP + 7) // 8)
    d[root + 32] = 0x82
    pack(d, root + 36, "I", rotate_sum(upcase, 32))
    pack(d, root + 52, "IQ", 3, len(upcase))
    label = "USBEXFAT"
    d[root + 64:root + 66] = bytes((0x83, len(label)))
    d[root + 66:root + 66 + len(label) * 2] = label.encode("utf-16le")
    d[root + 96:root + 192] = file_set("PROBE.TXT", 5, len(MSG), len(MSG))
    d[root + 192:root + 288] = file_set("BIG.BIN", 6, BIG_LEN, VALID)
    d[offset(5):offset(5) + len(MSG)] = MSG
    payload = bytes(((i * 19) ^ (i >> 4)) & 255 for i in range(VALID))
    # Bytes beyond ValidDataLength are deliberately not zero on media.
    d[offset(6):offset(6) + BIG_LEN] = payload + b"\xa7" * (BIG_LEN - VALID)
    return d


def image(output, style):
    end = FIRST + COUNT - 1
    last = end + 33
    mbr = bytearray(SECTOR)
    mbr[510:512] = b"\x55\xaa"
    table = bytearray(32 * SECTOR)
    if style == "mbr":
        mbr[498] = 7
        pack(mbr, 502, "II", FIRST, COUNT)
    else:
        mbr[450] = 0xee
        pack(mbr, 454, "II", 1, last)
        pack(table, 384, "16s16sQQ", uuid.UUID("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7").bytes_le,
             uuid.UUID(int=4).bytes_le, FIRST, end)

    def header(here, other, entries):
        h = bytearray(SECTOR)
        pack(h, 0, "8sIIIIQQQQ16sQIII", b"EFI PART", 0x10000, 92, 0, 0,
             here, other, 34, end, uuid.UUID(int=1).bytes_le,
             entries, 128, 128, binascii.crc32(table))
        pack(h, 16, "I", binascii.crc32(h[:92]))
        return h

    with output.open("xb") as f:
        f.truncate((last + 1) * SECTOR)
        f.write(mbr)
        if style == "gpt":
            f.write(header(1, last, 2))
            f.write(table)
            f.seek((last - 32) * SECTOR)
            f.write(table)
            f.write(header(last, 1, last - 32))
        f.seek(FIRST * SECTOR)
        f.write(volume())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--style", choices=("mbr", "gpt"), required=True)
    args = parser.parse_args()
    image(args.output, args.style)
