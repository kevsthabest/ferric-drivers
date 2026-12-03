#!/usr/bin/env python3
"""Convert a complete log; use check_gate_d_mmio.py to judge the evidence."""
import argparse
import json
from pathlib import Path
import re
import struct


def decode(raw: bytes) -> dict:
    match = re.fullmatch(rb"GATEDMM: record=([0-9A-F]{408})\r?\n", raw)
    if not match:
        raise ValueError("expected exactly one complete GATEDMM record")
    record = bytes.fromhex(match[1].decode("ascii"))
    if record[:4] != b"GD01":
        raise ValueError("unknown capture record version")
    vendor = record[16:28].decode("ascii")
    cap, = struct.unpack_from("<Q", record, 44)
    if vendor != "GenuineIntel" or cap & 0xff != 8:
        raise ValueError("unexpected CPU vendor or MTRR count")

    def word(offset: int) -> str:
        return f"0x{struct.unpack_from('<I', record, offset)[0]:08x}"

    def wide(offset: int) -> str:
        return f"0x{struct.unpack_from('<Q', record, offset)[0]:016x}"

    return {
        "schema": 1,
        "cpu_vendor": vendor,
        "vmm_version": word(4),
        "cpu_signature": word(8),
        "cpuid_edx": word(12),
        "cr0": word(28),
        "cr4": word(32),
        "pat": wide(36),
        "mtrrcap": wide(44),
        "mtrr_def_type": wide(52),
        "variable_mtrrs": [
            {"base": wide(n), "mask": wide(n + 8)} for n in range(60, 188, 16)
        ],
        "mappings": {
            "resident": {"pde": word(188), "pte": word(192)},
            "single_page": {"pde": word(196), "pte": word(200)},
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    try:
        with args.log.open("rb") as log:
            capture = decode(log.read(512))
    except (OSError, ValueError) as exc:
        parser.exit(1, f"GATEDMM decode refused: {exc}\n")
    print(json.dumps(capture, indent=2))


if __name__ == "__main__":
    main()
