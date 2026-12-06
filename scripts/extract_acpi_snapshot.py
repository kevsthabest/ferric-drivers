"""Extract ACPI evidence from already saved, independently pinned firmware bytes.

There is no live-memory reader, file discovery, port access or target transport.
The caller must establish the provenance and firmware classification of the
range pins and the same-boot association of the original RSDP receipt.
"""
from dataclasses import dataclass
from hashlib import sha256
from hmac import compare_digest
import re
import struct

from scripts.check_acpi_timer_chain import (
    Export, HEADER_SIZE, LIMIT, MAX_HEADER_DECLARED_SIZE, MAX_ROOT_SIZE,
    root_entries, validate,
)
from scripts.check_rsdp_capture import inspect_rsdp

MAX_TOTAL_BYTES = 4 * 1024 * 1024


@dataclass(frozen=True)
class RangePin:
    start: int
    stop: int
    boot: str
    sha256: str


def _hex(value, size):
    return (type(value) is str and re.fullmatch(r"[0-9a-f]{%d}" % size, value)
            and value != "0" * size)


def _export(start, data):
    return Export(start, data, sha256(data).hexdigest())


def extract(*, rsdp, rsdp_sha256, rsdp_boot, boot, pins, saved_ranges):
    """Return checked slices and a candidate, not fresh independent export pins."""
    if not _hex(boot, 32) or rsdp_boot != boot:
        raise ValueError("RSDP and snapshot must be pinned to the same boot")
    if (type(pins) not in (list, tuple) or not 1 <= len(pins) <= 32
            or type(saved_ranges) not in (list, tuple) or len(saved_ranges) != len(pins)):
        raise ValueError("snapshot range inventory does not match pins")
    prior_stop = total = 0
    regions = []
    for pin, data in zip(pins, saved_ranges, strict=True):
        if (type(pin) is not RangePin or type(pin.start) is not int or type(pin.stop) is not int
                or not 0 < pin.start < pin.stop <= LIMIT or pin.start < prior_stop
                or pin.boot != boot or not _hex(pin.sha256, 64)):
            raise ValueError("invalid, overlapping or different-boot firmware range pin")
        length = pin.stop - pin.start
        total += length
        if total > MAX_TOTAL_BYTES or type(data) is not bytes or len(data) != length:
            raise ValueError("snapshot byte extent differs from bounded pins")
        if not compare_digest(sha256(data).hexdigest(), pin.sha256):
            raise ValueError("snapshot SHA-256 differs from range pin")
        regions.append((pin.start, pin.stop, data))
        prior_stop = pin.stop

    def read(physical, count):
        for start, stop, raw in regions:
            if start <= physical < physical + count <= stop:
                offset = physical - start
                return raw[offset:offset + count]
        raise ValueError("ACPI read crosses an approved saved firmware range")

    def header(physical, upper):
        raw = read(physical, HEADER_SIZE)
        size, = struct.unpack_from("<I", raw, 4)
        if not HEADER_SIZE <= size <= upper:
            raise ValueError("invalid ACPI declared length")
        if not any(start <= physical < physical + size <= stop for start, stop, _ in regions):
            raise ValueError("ACPI declared extent crosses an approved saved firmware range")
        return raw, size

    info = inspect_rsdp(rsdp, rsdp_sha256)
    address = info["xsdt"] or info["rsdt"]
    _, size = header(address, MAX_ROOT_SIZE)
    root = _export(address, read(address, size))
    if sum(root.data) & 0xff:
        raise ValueError("ACPI root checksum mismatch")
    addresses = root_entries(root.data, address, bool(info["xsdt"]))
    headers, fadts = [], []
    for physical in addresses:
        raw, size = header(physical, MAX_HEADER_DECLARED_SIZE)
        headers.append(_export(physical, raw))
        if raw[:4] == b"FACP":
            fadts.append((physical, size))
    if len(fadts) != 1:
        raise ValueError("exactly one linked FADT is required")
    physical, size = fadts[0]
    if size > MAX_ROOT_SIZE:
        raise ValueError("FADT exceeds supported extent")
    fadt = _export(physical, read(physical, size))
    candidate = validate(rsdp=rsdp, rsdp_sha256=rsdp_sha256, root=root, headers=headers,
                         fadt=fadt, firmware_spans=tuple((a, b) for a, b, _ in regions))
    return {"kind": "acpi_chain_from_pinned_snapshot_v1", "boot": boot, "root": root,
            "headers": tuple(headers), "fadt": fadt, "timer_candidate": candidate,
            "range_pins": tuple(pins), "live_capture_performed": False}
