#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Make write pins only from build-usb-mixed-fixture.py FAT16 test geometry."""
import argparse
from pathlib import Path
import struct

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("image", type=Path)
p.add_argument("prefix", type=Path)
a = p.parse_args()
count = 139264 + 96 + 33
if not a.image.is_file() or a.image.stat().st_size != count * 512:
    p.error("not a regular mixed FAT16 fixture image")
with a.image.open("rb") as f:
    first = f.read(512)
    if first[510:] != b"\x55\xaa":
        p.error("invalid fixture")
    for suffix, magic, slot, lba, length in [
        ("fat", b"FATPIN01", 1, 102400, 32768),
        ("exfat", b"EXFPIN01", 2, 139264, 96),
    ]:
        f.seek(lba * 512)
        boot = f.read(512)
        if boot[510:] != b"\x55\xaa" or (magic == b"EXFPIN01" and boot[3:11] != b"EXFAT   "):
            p.error("invalid fixture volume")
        out = a.prefix.with_suffix("." + suffix)
        with out.open("xb") as o:
            o.write(magic + struct.pack("<B3xIII", slot, count, lba, length) + first + boot)
