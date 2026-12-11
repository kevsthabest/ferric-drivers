#!/usr/bin/env python3
"""Triage a PCIEVID capture for the DynaBook standalone audio review.

Only reports contradictions and coverage limits. No hardware access and no
positive ownership verdict, even with no PCI conflicts reported.
"""
import argparse
import json
import re
from pathlib import Path

AUDIO = (0, 6, 0)
ROUTER = (0, 7, 0)
START = "PCIEVID: BEGIN buses=00-04 readonly=1"
END = "PCIEVID: END"
BDF = re.compile(r"PCI BDF=([0-9A-F]{2}):([0-9A-F]{2})\.([0-9A-F]{2})")
ROW = re.compile(r"([0-9A-F]{2}):((?: [0-9A-F]{8}){4})")


def parse_capture(raw):
    lines = raw.splitlines()
    if len(lines) < 3 or lines[0] != START or lines[-1] != END:
        raise ValueError("expected one complete, unmodified PCIEVID 00–04 capture")
    rows = {}
    at = 1
    while at < len(lines) - 1:
        m = BDF.fullmatch(lines[at])
        if not m or at + 17 > len(lines) - 1:
            raise ValueError("missing BDF or incomplete PCI function")
        addr = tuple(int(v, 16) for v in m.groups())
        if addr[0] > 4 or addr[1] > 31 or addr[2] > 7 or (rows and addr <= next(reversed(rows))):
            raise ValueError("BDF out of range, duplicate, or out of order")
        words = []
        for offset, line in enumerate(lines[at + 1:at + 17]):
            m = ROW.fullmatch(line)
            if not m or int(m[1], 16) != 16 * offset:
                raise ValueError("missing, malformed, or out-of-order config row")
            words.extend(int(v, 16) for v in m[2].split())
        if words[0] & 0xffff in (0, 0xffff):
            raise ValueError("present PCI row has absent-function vendor value")
        rows[addr] = words
        at += 17
    return rows


def bdf(addr):
    return "{:02X}:{:02X}.{:02X}".format(*addr)


def io_bases(words, count):
    i = 4
    while i < 4 + count:
        bar = words[i]
        if bar != 0xffffffff and bar & 1:
            if bar & ~3:
                yield bar & ~3
            i += 1
        else:
            # The upper half of a 64-bit memory BAR isn't another BAR.
            i += 2 if bar != 0xffffffff and (bar & 6) == 4 else 1


def inspect(rows, base):
    if base < 0x1000 or base > 0xff00 or base & 255:
        raise ValueError("candidate I/O window must be high, aligned, and 256 bytes")
    a, isa = rows.get(AUDIO), rows.get(ROUTER)
    if not a or a[0] != 0x545110b9 or a[2] != 0x04010001 or a[11] != 0x00041179:
        raise ValueError("wrong or missing Toshiba rev-01 M5451")
    if not isa or isa[0] != 0x153310b9 or sum(w[0] == 0x153310b9 for w in rows.values()) != 1:
        raise ValueError("wrong, missing, or ambiguous M1533 router")
    candidates = []
    for addr, w in rows.items():
        if addr == AUDIO:
            continue
        cmd, sts = w[1] & 0xffff, w[1] >> 16
        line, pin = w[15] & 0xff, (w[15] >> 8) & 0xff
        alerts = []
        if 1 <= pin <= 4 and line == 11 and not cmd & 0x0400:
            alerts.append("reports_irq11_without_pci_interrupt_disable")
        if 1 <= pin <= 4 and sts & 8 and not cmd & 0x0400:
            alerts.append("pci_status_reports_interrupt_pending")
        if cmd & 1:
            header = (w[3] >> 16) & 0x7f
            for io in io_bases(w, {0: 6, 1: 2, 2: 1}.get(header, 0)):
                if base <= io < base + 256:
                    alerts.append(f"enabled_io_bar_base_inside_candidate:{io:04X}")
        if alerts:
            candidates.append({
                "bdf": bdf(addr), "id": f"{w[0] & 0xffff:04X}:{w[0] >> 16:04X}",
                "command": f"{cmd:04X}", "interrupt_line": line, "interrupt_pin": pin,
                "findings": alerts,
            })
    return {
        "verdict": "ownership_not_established",
        "candidate_io_window": f"{base:04X}-{base + 255:04X}",
        "audio": {"bdf": bdf(AUDIO), "bar0": f"{a[4]:08X}", "command": f"{a[1] & 0xffff:04X}",
                  "interrupt_line": a[15] & 0xff, "interrupt_pin": (a[15] >> 8) & 0xff},
        "router": {"bdf": bdf(ROUTER), "pir48": f"{isa[18]:08X}", "pir4c": f"{isa[19]:08X}"},
        "pci_candidates_to_explain": candidates,
        "limitations": [
            "IRQ line is firmware metadata, not proof of physical routing or inactivity.",
            "BAR bases are not sized; ranges may overlap from below.",
            "No proof of bridge routing, buses beyond 04, legacy or firmware reservations, IVT/PIC state or engine idle.",
            "No native setup receipt, permission to assign resources, or playback grant.",
        ],
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("capture", type=Path)
    p.add_argument("--io-base", required=True, type=lambda s: int(s, 0))
    a = p.parse_args()
    try:
        if a.capture.stat().st_size > 4 * 1024 * 1024:
            raise ValueError("capture exceeds PCIEVID's bounded format")
        print(json.dumps(inspect(parse_capture(a.capture.read_text(encoding="ascii")), a.io_base),
                         indent=2))
    except (OSError, UnicodeError, ValueError) as e:
        p.exit(2, f"Refused: {e}\n")


if __name__ == "__main__":
    main()
