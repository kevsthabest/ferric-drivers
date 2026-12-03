#!/usr/bin/env python3
"""Normalize the PE COFF timestamp in PX-patched JLMs for reproducible artifacts."""
from __future__ import annotations

import os
import struct
import sys
from pathlib import Path


def normalize_pe_timestamp(data: bytes, timestamp: int) -> bytes:
    if not 0 <= timestamp <= 0xFFFFFFFF:
        raise ValueError("timestamp is outside the PE COFF field")
    if len(data) < 0x40 or data[:2] != b"MZ":
        raise ValueError("missing DOS header")
    pe_offset = struct.unpack_from("<I", data, 0x3C)[0]
    if pe_offset < 0x40 or pe_offset + 12 > len(data):
        raise ValueError("PE header offset is outside the file")
    if data[pe_offset : pe_offset + 4] != b"PX\0\0":
        raise ValueError("expected PX-patched JLM signature")
    result = bytearray(data)
    struct.pack_into("<I", result, pe_offset + 8, timestamp)
    return bytes(result)


def main(argv: list[str]) -> int:
    if not argv:
        print("usage: normalize_pe_timestamp.py FILE...", file=sys.stderr)
        return 2
    raw_timestamp = os.environ.get("SOURCE_DATE_EPOCH", "0")
    try:
        timestamp = int(raw_timestamp, 10)
        # An invalid input must not leave an earlier artifact rewritten.
        # A failure during the subsequent writes is still an I/O error.
        pending = []
        for name in argv:
            path = Path(name)
            pending.append((path, normalize_pe_timestamp(path.read_bytes(), timestamp)))
        for path, data in pending:
            path.write_bytes(data)
    except (OSError, ValueError) as exc:
        print(f"normalize_pe_timestamp: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
