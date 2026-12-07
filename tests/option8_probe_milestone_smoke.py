"""Trace milestone sites on unchanged probe binaries; emulator-only."""
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from option8_probe_timing_smoke import execute, NASM, ROOT, SOURCES

# Exact instructions in the current source. A missing or ambiguous listing
# match fails the rehearsal instead of silently using a different site.
SITES = {
    "pci": {"mov byte [fn],0": "device_scan", "mov dx,record": "present_function"},
    "cardbus": {"mov eax, 0x80000000": "function_entry", "mov si, msg_dump": "dump_row"},
}
LINE = re.compile(r"^\s*\d+\s+([0-9A-F]{8})\s+\S+\s+([^;]+)")


def offsets(listing, sites):
    seen = {}
    for line in listing.splitlines():
        m = LINE.match(line)
        if not m:
            continue
        statement = m[2].strip()
        if statement in sites:
            name = sites[statement]
            address = int(m[1], 16)
            if name in seen.values() or address in seen:
                raise ValueError("ambiguous milestone")
            seen[address] = name
    if set(seen.values()) != set(sites.values()):
        raise ValueError(f"missing milestone: {set(sites.values()) - set(seen.values())}")
    return seen


class ProbeMilestones(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.inputs = {}
        for key, source in SOURCES.items():
            plain = Path(folder.name) / f"{key}.com"
            listing = Path(folder.name) / f"{key}.lst"
            subprocess.run([NASM, "-f", "bin", "-DOPTION8_PROBE_TIMING=1", "-l", str(listing),
                            "-o", str(plain), source], cwd=ROOT, check=True)
            cls.inputs[key] = plain.read_bytes(), offsets(listing.read_text(), SITES[key])

    def observe(self, probe, present):
        raw, sites = self.inputs[probe]
        baseline = execute(raw, present=present, ticks=(10, 20))
        points = []
        body, status, events, ports = execute(raw, present=present, ticks=(10, 20),
            milestone_offsets=sites, milestones=points)
        self.assertEqual((body, status, ports), (baseline[0], baseline[1], baseline[3]))
        self.assertEqual(status, 0)
        self.assertEqual([e for e in events if e != "milestone"], baseline[2])
        self.assertEqual(events.count("milestone"), len(points))
        indices = [i for i, kind in enumerate(events) if kind == "milestone"]
        self.assertTrue(all(events.index("tick") < i < events.index("trailer")-1
                            for i in indices))
        self.assertEqual([n for _, n in points], sorted(n for _, n in points))
        return [label for label, _ in points]

    def test_pci_milestones_include_device_scan_and_present_functions(self):
        points = self.observe("pci", True)
        self.assertEqual(points.count("device_scan"), 160)
        self.assertEqual(points.count("present_function"), 28)

    def test_pci_empty_buses_still_have_milestones(self):
        self.assertEqual(self.observe("pci", False), ["device_scan"]*160)

    def test_cardbus_rows_and_absent_functions_take_expected_paths(self):
        self.assertEqual(self.observe("cardbus", True),
                         (["function_entry"] + ["dump_row"]*16)*2)
        self.assertEqual(self.observe("cardbus", False), ["function_entry"]*2)

    def test_listing_drift_refuses_instead_of_losing_coverage(self):
        sites = {"nop": "sample"}
        with self.assertRaisesRegex(ValueError, "missing milestone"):
            offsets(" 1 00000000 90 pause", sites)
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            offsets(" 1 00000000 90 nop\n 2 00000001 90 nop", sites)


if __name__ == "__main__":
    unittest.main()
