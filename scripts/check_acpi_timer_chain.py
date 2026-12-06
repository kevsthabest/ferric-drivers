"""Bind saved ACPI root/header/FADT files to a pinned DOS RSDP receipt.

This verifier never follows a physical pointer. A trusted collector must
separately authenticate same-boot capture provenance and approved firmware
memory spans; digests must come from those receipts, not the files here.
"""
from dataclasses import dataclass
import hashlib
import hmac
import re
import struct

from scripts.check_rsdp_capture import inspect_rsdp
from scripts.check_watchdog_fadt import inspect_fadt

HEADER_SIZE = 36
MAX_ROOT_SIZE = 4096
MAX_ROOT_ENTRIES = 128
MAX_HEADER_DECLARED_SIZE = 1 << 20
LIMIT = 1 << 32  # Conservative, fixed 32-bit DOS qualification lane.


@dataclass(frozen=True)
class Export:
    physical: int
    data: bytes
    sha256: str


def _read_export(export, spans, limit, *, header_only=False):
    data = export.data
    if type(data) is not bytes or not HEADER_SIZE <= len(data) <= limit:
        raise ValueError("invalid ACPI export size")
    if type(export.physical) is not int or not 0 < export.physical < LIMIT:
        raise ValueError("invalid ACPI capture address")
    declared, = struct.unpack_from("<I", data, 4)
    if not HEADER_SIZE <= declared <= (MAX_HEADER_DECLARED_SIZE if header_only else limit):
        raise ValueError("invalid ACPI declared length")
    end = export.physical + declared
    if not any(start <= export.physical < end <= stop for start, stop in spans):
        raise ValueError("ACPI table crosses an approved firmware range")
    if not isinstance(export.sha256, str) or not re.fullmatch(r"[a-fA-F0-9]{64}", export.sha256):
        raise ValueError("independent ACPI export digest required")
    if not hmac.compare_digest(export.sha256.lower(), hashlib.sha256(data).hexdigest()):
        raise ValueError("ACPI export digest mismatch")
    if not header_only and (len(data) != declared or sum(data) & 0xff):
        raise ValueError("ACPI table length or checksum mismatch")
    return data


def root_entries(table, address, xsdt):
    """Decode bounded entries only after the caller verifies root extent and checksum."""
    signature, width = (b"XSDT", 8) if xsdt else (b"RSDT", 4)
    body = table[HEADER_SIZE:]
    if table[:4] != signature or len(body) % width or not 1 <= len(body) // width <= MAX_ROOT_ENTRIES:
        raise ValueError("invalid ACPI root signature or entry count")
    addresses = [cell[0] for cell in struct.iter_unpack("<Q" if width == 8 else "<I", body)]
    if any(not 0 < value < LIMIT or value == address for value in addresses) or len(set(addresses)) != len(addresses):
        raise ValueError("duplicate, self-referencing or invalid ACPI root entry")
    return addresses


def validate(*, rsdp, rsdp_sha256, root, headers, fadt, firmware_spans):
    """Return a timer candidate only after validating the entire supplied chain."""
    if (not isinstance(firmware_spans, (tuple, list)) or not 1 <= len(firmware_spans) <= 32
            or any(not isinstance(span, (tuple, list)) or len(span) != 2
                   for span in firmware_spans)
            or any(type(start) is not int or type(stop) is not int or not 0 < start < stop <= LIMIT
                   for start, stop in firmware_spans)):
        raise ValueError("missing or invalid independently approved firmware ranges")
    info = inspect_rsdp(rsdp, rsdp_sha256)
    address = info["xsdt"] or info["rsdt"]
    if root.physical != address:
        raise ValueError("ACPI root address differs from the RSDP")
    table = _read_export(root, firmware_spans, MAX_ROOT_SIZE)
    addresses = root_entries(table, address, bool(info["xsdt"]))
    if not isinstance(headers, (tuple, list)) or len(headers) != len(addresses):
        raise ValueError("ACPI root header index is incomplete")
    fadt_headers = []
    occupied = [(root.physical, root.physical + len(table))]
    for header, expected in zip(headers, addresses, strict=True):
        if header.physical != expected:
            raise ValueError("ACPI root header index does not match exact entries")
        raw = _read_export(header, firmware_spans, HEADER_SIZE, header_only=True)
        declared, = struct.unpack_from("<I", raw, 4)
        occupied.append((expected, expected + declared))
        if raw[:4] == b"FACP":
            fadt_headers.append((header.physical, raw))
    occupied.sort()
    if any(end > next_start for (_, end), (next_start, _) in zip(occupied, occupied[1:])):
        raise ValueError("overlapping ACPI table exports")
    if len(fadt_headers) != 1 or fadt_headers[0][0] != fadt.physical:
        raise ValueError("exactly one linked FADT is required")
    full = _read_export(fadt, firmware_spans, MAX_ROOT_SIZE)
    if full[:HEADER_SIZE] != fadt_headers[0][1]:
        raise ValueError("linked FADT header changed between captures")
    return inspect_fadt(full, fadt.sha256)
