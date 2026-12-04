#!/usr/bin/env python3
"""Offline consistency check for normalized DynaBook Gate D evidence.

This does not collect, authenticate, or qualify evidence. No hardware access.
"""
import argparse
import json
import re
from pathlib import Path

MAX_BYTES = 65536
TOP = 1 << 32
ROOT = (0x40100000, 0xFEEA0000)  # Half-open PCI0._CRS high window.
CARD = {"CardBus child": (0xF7D00000, 0xF7E00000),
        "CardBus socket": (0xF7E00000, 0xF7E01000)}
PLATFORM = "ss2000m-ds75p2-bios120"
# Observed resource classes and prior measured extents, not live size probes.
ENDPOINTS = {
    "audio": 0x1000, "ethernet_mmio": 0x1000, "ethernet_flash": 0x20000,
    "ohci0": 0x1000, "ohci1": 0x1000, "ehci": 0x100, "sd": 0x200,
}
FIXED = {"graphics": (0xF7F00000, 0xFE000000)}
CONTEXT = {"platform", "profile", "boot_id", "pci_sha256"}


class Refusal(ValueError):
    """Malformed, incomplete or inconsistent evidence."""


def fields(value, keys, label):
    if type(value) is not dict or set(value) != set(keys):
        raise Refusal(f"{label}: missing or unexpected field")


def context(value):
    fields(value, CONTEXT, "capture context")
    if value["platform"] != PLATFORM or type(value["profile"]) is not int or value["profile"] != 8:
        raise Refusal("not the specified DynaBook / Profile 8")
    for key, pattern in (("boot_id", r"[A-Za-z0-9._-]{1,80}"),
                         ("pci_sha256", r"[0-9a-f]{64}")):
        if type(value[key]) is not str or not re.fullmatch(pattern, value[key]):
            raise Refusal(f"invalid {key}")


def u32(value, label):
    if type(value) is not int or not 0 <= value < TOP:
        raise Refusal(f"{label}: not an unsigned 32-bit integer")
    return value


def span(start, size, label):
    start = u32(start, label)
    if type(size) is not int or size <= 0 or start + size > TOP:
        raise Refusal(f"{label}: invalid or overflowing range")
    return start, start + size


def bar(raw, size, label, flags):
    raw = u32(raw, label)
    base = raw & ~0xF
    if raw & 0xF != flags or not base or base % size:
        raise Refusal(f"{label}: wrong BAR encoding or alignment")
    return span(base, size, label)


def overlap(a, b):
    return a[0] < b[1] and b[0] < a[1]


def validate(report):
    fields(report, {"schema", "pci", "firmware"}, "report")
    if type(report["schema"]) is not int or report["schema"] != 1:
        raise Refusal("unsupported schema")
    p, f = report["pci"], report["firmware"]
    fields(p, {"context", "agp_bar0", "agp_bc", "bars"}, "PCI")
    fields(f, {"context", "source", "reserved"}, "firmware")
    context(p["context"])
    context(f["context"])
    if p["context"] != f["context"]:
        raise Refusal("firmware evidence does not match PCI boot and capture")
    if f["source"] != "evaluated-pnp0c01":
        raise Refusal("an evaluated PNP0C01 reservation list is required")
    if type(f["reserved"]) is not list or not 1 <= len(f["reserved"]) <= 256:
        raise Refusal("missing or invalid motherboard reservations")
    reservations = []
    for item in f["reserved"]:
        fields(item, {"base", "length"}, "reservation")
        reservations.append(span(item["base"], item["length"], "reservation"))
    if u32(p["agp_bc"], "M1644 BC") & 0xF != 8:
        raise Refusal("unsupported M1644 aperture size encoding")
    fields(p["bars"], ENDPOINTS, "endpoint BARs")
    ranges = {**CARD, **FIXED, "AGP": bar(p["agp_bar0"], 0x4000000, "AGP", 8)}
    for name, size in ENDPOINTS.items():
        ranges[name] = bar(p["bars"][name], size, name, 0)
    seen = {}
    for name, region in ranges.items():
        if not ROOT[0] <= region[0] < region[1] <= ROOT[1]:
            raise Refusal(f"{name}: outside static PCI root window")
        if any(overlap(region, entry) for entry in reservations):
            raise Refusal(f"{name}: overlaps motherboard reservation")
        for other, prior in seen.items():
            if overlap(region, prior):
                raise Refusal(f"{name}: overlaps {other}")
        seen[name] = region
    return "consistent-only"


def no_duplicates(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise Refusal(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def parse(raw):
    if not 0 < len(raw) <= MAX_BYTES:
        raise Refusal("missing or oversized JSON record")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=no_duplicates)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    try:
        with parser.parse_args().report.open("rb") as file:
            print(validate(parse(file.read(MAX_BYTES + 1))))
    except (OSError, ValueError, RecursionError) as exc:
        parser.exit(1, f"refused: {exc}\n")


if __name__ == "__main__":
    main()
