#!/usr/bin/env python3
"""Disposable FAT/exFAT/NTFS mixed media, slots 1, 2 and 4."""
import argparse
import binascii
import importlib.util
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import uuid

S = 512
NTFS, FAT = 51200, 102400
NTFS_COUNT = 49152
FAT_SIZES = {12: 4096, 16: 32768, 32: 98304}
ROOT = Path(__file__).resolve().parent

def local_module(name, filename):
    spec = importlib.util.spec_from_file_location(name, ROOT / filename)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

def make(output, style, bits):
    ntfs = local_module("ntfs_fixture", "build-usb-ntfs-fixture.py")
    exfat = local_module("exfat_fixture", "build-usb-exfat-fixture.py")
    fat_count = FAT_SIZES[bits]
    exfat_start = FAT + fat_count + 4096
    exfat.FIRST = exfat_start
    rows = [(1, {12: 1, 16: 6, 32: 12}[bits], FAT, fat_count),
            (2, 7, exfat_start, exfat.COUNT), (4, 7, NTFS, NTFS_COUNT)]
    end = exfat_start + exfat.COUNT - 1
    last = end + 33
    mbr = bytearray(S)
    mbr[510:] = b"\x55\xaa"
    table = bytearray(32 * S)
    if style == "gpt":
        mbr[450] = 0xee
        struct.pack_into("<II", mbr, 454, 1, last)
    for slot, kind, lba, n in rows:
        if style == "mbr":
            row = 446 + (slot - 1) * 16
            mbr[row + 4] = kind
            struct.pack_into("<II", mbr, row + 8, lba, n)
        else:
            struct.pack_into("<16s16sQQ", table, 128 * (slot - 1),
                uuid.UUID("ebd0a0a2-b9e5-4433-87c0-68b6b72699c7").bytes_le,
                uuid.UUID(int=slot).bytes_le, lba, lba + n - 1)
    def header(here, other, entries):
        h = bytearray(S)
        struct.pack_into("<8sIIIIQQQQ16sQIII", h, 0, b"EFI PART", 0x10000, 92, 0, 0,
                         here, other, 34, end, uuid.UUID(int=0xbeef).bytes_le,
                         entries, 128, 128, binascii.crc32(table))
        struct.pack_into("<I", h, 16, binascii.crc32(h[:92]))
        return h

    with tempfile.TemporaryDirectory(prefix="mixed-fs-") as td, output.open("xb") as out:
        tmp = Path(td)
        raw = tmp / "ntfs.img"
        ntfs.make_image(raw, "mbr")
        fat = tmp / "fat.img"
        with fat.open("xb") as f:
            f.truncate(fat_count * S)
        subprocess.run(["mkfs.fat", "-F", str(bits), "-s", "1" if bits == 32 else "2", "-n", "FERRICFAT", str(fat)], check=True)
        text = tmp / "PROBE.TXT"
        text.write_bytes(f"FERRIC FAT{bits} mixed partition one\r\n".encode("ascii"))
        subprocess.run(["mcopy", "-i", fat, text, "::/PROBE.TXT"], check=True)
        out.truncate((last + 1) * S)
        out.write(mbr)
        if style == "gpt":
            out.write(header(1, last, 2))
            out.write(table)
            out.seek((last - 32) * S)
            out.write(table)
            out.write(header(last, 1, last - 32))
        with raw.open("rb") as f:
            out.seek(NTFS * S)
            f.seek(NTFS * S)
            data = f.read(NTFS_COUNT * S)
            if len(data) != NTFS_COUNT * S:
                raise ValueError("NTFS fixture truncated")
            out.write(data)
        with fat.open("rb") as f:
            out.seek(FAT * S)
            shutil.copyfileobj(f, out)
        out.seek(exfat_start * S)
        out.write(exfat.volume())

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("--style", choices=("mbr", "gpt"), required=True)
    p.add_argument("--fat-bits", type=int, choices=(12, 16, 32), default=16)
    a = p.parse_args()
    make(a.output, a.style, a.fat_bits)
