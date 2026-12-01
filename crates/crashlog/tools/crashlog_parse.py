#!/usr/bin/env python3
"""Host-side parser for CRASHLOG.BIN rings (CRASHLOG format v1).

This file is the single definition of the 512-byte record layout; the
recorder JLM (asm/crashlog_jlm.asm), the DOS reader (asm/crashlog.asm)
and the tests mirror these constants. Change the layout here first and
everywhere else in the same commit, or not at all.

A ring file is 64 records x 512 B with no header: order is carried by
the per-record sequence number, so a torn write costs at most the one
record whose CRC or tail magic fails.

Usage:
    crashlog_parse.py CRASHLOG.BIN [--json]
"""

from __future__ import annotations

import argparse
import json
import struct
import sys

RECORD_SIZE = 512
RING_RECORDS = 64
RING_SIZE = RECORD_SIZE * RING_RECORDS

MAGIC = b"CLG1"
FORMAT_VERSION = 1
TAIL_MAGIC = 0x4C43  # "CL"
STACK_FILL = 0xA5

# Record field offsets (see docs/crashlog-design.md).
OFF_MAGIC = 0x000
OFF_VERSION = 0x004
OFF_LENGTH = 0x006
OFF_SEQUENCE = 0x008
OFF_RTC = 0x00C  # 8 BCD bytes: sec, min, hour, dow, day, month, year, century
OFF_EXCEPTION = 0x014
OFF_FLAGS = 0x015
OFF_ERROR = 0x018
OFF_REGS = 0x01C  # 21 dwords, REG_NAMES order
OFF_CSIP_BYTES = 0x070  # 16 bytes at [CS:IP]
OFF_STACK = 0x080  # 192 bytes from SS:ESP
OFF_TAG = 0x140  # 16 bytes, NUL/space padded
OFF_INSTR = 0x150  # reserved region head: Ferric instrumentation fields
OFF_CRC = 0x1FC
OFF_TAIL = 0x1FE

REG_NAMES = (
    "EDI", "ESI", "EBP", "EBX", "EDX", "ECX", "EAX",
    "INT", "ERROR", "EIP", "CS", "EFLAGS", "ESP", "SS",
    "ES", "DS", "FS", "GS", "CR0", "CR2", "CR4",
)

# Instrumentation fields at the head of the reserved region. In format
# v1 nothing populates them; they are zero in every record the current
# recorder writes, and readers label them "not populated". Their
# arrival must not bump the format version.
INSTR_FIELDS = ("ESP_WATERMARK", "DMA_PHYS", "DMA_LIN", "TAIL_CANARY")
INSTR_SIZE = 4 * len(INSTR_FIELDS)
RESERVED_SIZE = OFF_CRC - OFF_INSTR  # 172 bytes including INSTR_FIELDS

FLAG_EDD = 0x01
FLAG_CHS = 0x02
FLAG_RETRIED = 0x04
FLAG_STACK_PADDED = 0x08
FLAG_CSIP_PADDED = 0x10

RTC_FIELDS = ("sec", "min", "hour", "dow", "day", "month", "year", "century")


def crc16_ccitt(data: bytes, init: int = 0xFFFF) -> int:
    """CRC-16/CCITT-FALSE (poly 0x1021), bitwise — the JLM uses the
    same bitwise form at fault time because its work must stay small
    and bounded."""
    crc = init
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            if crc & 0x8000:
                crc = ((crc << 1) ^ 0x1021) & 0xFFFF
            else:
                crc = (crc << 1) & 0xFFFF
    return crc


def record_crc(record: bytes) -> int:
    """CRC over the whole record with the CRC field treated as its
    stored bytes except the field itself is excluded by construction:
    the CRC covers [0, OFF_CRC), exactly the bytes before it."""
    return crc16_ccitt(record[:OFF_CRC])


def parse_record(raw: bytes) -> dict | None:
    """Parse one 512-byte slot. Returns None for an empty slot (all
    zero / no magic); otherwise a dict with a 'valid' flag — a torn or
    corrupted record still parses structurally but fails validity."""
    if len(raw) != RECORD_SIZE:
        raise ValueError(f"record must be {RECORD_SIZE} bytes, got {len(raw)}")
    if raw[OFF_MAGIC:OFF_MAGIC + 4] != MAGIC:
        return None
    version, length = struct.unpack_from("<HH", raw, OFF_VERSION)
    sequence, = struct.unpack_from("<I", raw, OFF_SEQUENCE)
    rtc = {name: raw[OFF_RTC + i] for i, name in enumerate(RTC_FIELDS)}
    exception = raw[OFF_EXCEPTION]
    flags = raw[OFF_FLAGS]
    error, = struct.unpack_from("<I", raw, OFF_ERROR)
    regs = dict(zip(REG_NAMES, struct.unpack_from("<21I", raw, OFF_REGS)))
    csip = raw[OFF_CSIP_BYTES:OFF_CSIP_BYTES + 16]
    stack = raw[OFF_STACK:OFF_STACK + 192]
    tag = raw[OFF_TAG:OFF_TAG + 16]
    instr = dict(zip(INSTR_FIELDS, struct.unpack_from("<4I", raw, OFF_INSTR)))
    crc_stored, tail = struct.unpack_from("<HH", raw, OFF_CRC)
    valid = (
        version == FORMAT_VERSION
        and length == RECORD_SIZE
        and tail == TAIL_MAGIC
        and crc_stored == record_crc(raw)
    )
    return {
        "valid": valid,
        "version": version,
        "sequence": sequence,
        "rtc": rtc,
        "exception": exception,
        "flags": flags,
        "error": error,
        "regs": regs,
        "csip_bytes": csip,
        "stack": stack,
        "tag": tag,
        "instr": instr,
        "crc": crc_stored,
    }


def parse_ring(data: bytes) -> list[dict]:
    """Parse a whole ring image; returns the valid records sorted by
    sequence ascending. Invalid/torn slots are skipped — the ring's
    contract is that one bad slot never hides the others."""
    if len(data) != RING_SIZE:
        raise ValueError(f"ring must be {RING_SIZE} bytes, got {len(data)}")
    records = []
    for slot in range(RING_RECORDS):
        rec = parse_record(data[slot * RECORD_SIZE:(slot + 1) * RECORD_SIZE])
        if rec is not None and rec["valid"]:
            records.append(rec)
    records.sort(key=lambda r: r["sequence"])
    return records


def build_record(*, sequence: int, exception: int, error: int = 0,
                 flags: int = 0, rtc: bytes = b"\x00" * 8,
                 regs: dict | None = None, csip_bytes: bytes = b"\x00" * 16,
                 stack: bytes = b"\x00" * 192, tag: bytes = b"",
                 instr: dict | None = None) -> bytes:
    """Assemble a valid v1 record (used by the round-trip tests and by
    host-side tooling that needs synthetic rings)."""
    raw = bytearray(RECORD_SIZE)
    raw[OFF_MAGIC:OFF_MAGIC + 4] = MAGIC
    struct.pack_into("<HH", raw, OFF_VERSION, FORMAT_VERSION, RECORD_SIZE)
    struct.pack_into("<I", raw, OFF_SEQUENCE, sequence)
    raw[OFF_RTC:OFF_RTC + 8] = rtc[:8].ljust(8, b"\x00")
    raw[OFF_EXCEPTION] = exception & 0xFF
    raw[OFF_FLAGS] = flags & 0xFF
    struct.pack_into("<I", raw, OFF_ERROR, error)
    regs = regs or {}
    struct.pack_into("<21I", raw, OFF_REGS,
                     *(regs.get(name, 0) for name in REG_NAMES))
    raw[OFF_CSIP_BYTES:OFF_CSIP_BYTES + 16] = csip_bytes[:16].ljust(16, b"\x00")
    raw[OFF_STACK:OFF_STACK + 192] = stack[:192].ljust(192, b"\x00")
    raw[OFF_TAG:OFF_TAG + 16] = tag[:16].ljust(16, b"\x00")
    instr = instr or {}
    struct.pack_into("<4I", raw, OFF_INSTR,
                     *(instr.get(name, 0) for name in INSTR_FIELDS))
    struct.pack_into("<H", raw, OFF_CRC, record_crc(bytes(raw)))
    struct.pack_into("<H", raw, OFF_TAIL, TAIL_MAGIC)
    return bytes(raw)


def _bcd(byte: int) -> int:
    return ((byte >> 4) * 10) + (byte & 0x0F)


def format_record(rec: dict) -> str:
    rtc = rec["rtc"]
    when = (f"{_bcd(rtc['century']):02d}{_bcd(rtc['year']):02d}-"
            f"{_bcd(rtc['month']):02d}-{_bcd(rtc['day']):02d} "
            f"{_bcd(rtc['hour']):02d}:{_bcd(rtc['min']):02d}:{_bcd(rtc['sec']):02d}")
    r = rec["regs"]
    tag = rec["tag"].split(b"\x00")[0].decode("ascii", errors="replace")
    lines = [
        f"seq={rec['sequence']} rtc={when} exception={rec['exception']:02X}h "
        f"error={rec['error']:08X} flags={rec['flags']:02X} tag={tag!r}",
        f"EAX={r['EAX']:08X} EBX={r['EBX']:08X} ECX={r['ECX']:08X} EDX={r['EDX']:08X}",
        f"ESI={r['ESI']:08X} EDI={r['EDI']:08X} EBP={r['EBP']:08X}",
        f"SS:ESP={r['SS']:04X}:{r['ESP']:08X} CS:EIP={r['CS']:04X}:{r['EIP']:08X}",
        f"DS={r['DS']:04X} ES={r['ES']:04X} FS={r['FS']:04X} GS={r['GS']:04X} "
        f"EFLAGS={r['EFLAGS']:08X}",
        f"CR0={r['CR0']:08X} CR2={r['CR2']:08X} CR4={r['CR4']:08X}",
        "CSIP: " + " ".join(f"{b:02X}" for b in rec["csip_bytes"]),
        "instr (reserved, not populated in v1): "
        + " ".join(f"{k}={v:08X}" for k, v in rec["instr"].items()),
    ]
    return "\n".join(lines)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description="Dump a CRASHLOG.BIN ring, newest first.")
    ap.add_argument("path")
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    data = open(args.path, "rb").read()
    records = parse_ring(data)
    if args.json:
        out = []
        for rec in reversed(records):
            item = dict(rec)
            item["csip_bytes"] = rec["csip_bytes"].hex()
            item["stack"] = rec["stack"].hex()
            item["tag"] = rec["tag"].hex()
            out.append(item)
        print(json.dumps(out, indent=2))
    else:
        for rec in reversed(records):
            print(format_record(rec))
            print("---")
        print(f"{len(records)} valid record(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
