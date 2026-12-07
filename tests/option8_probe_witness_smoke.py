"""Exercise actual witness assembly in a CPU emulator, never on a device."""
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from option8_probe_timing_smoke import execute, NASM, ROOT, SOURCES, TRAILER


def witness_rows(raw):
    if len(raw) != 3 + 256*16:
        raise ValueError("wrong fixture size")
    count, overflow = struct.unpack_from("<HB", raw)
    if overflow or count > 256:
        raise ValueError("fixture overflow")
    return list(struct.iter_unpack("<IIII", raw[3:3+count*16]))


class FixtureTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.binaries = {}
        for key, source in SOURCES.items():
            for fixture in (False, True):
                path = Path(temp.name) / f"{key}{int(fixture)}.com"
                cmd = [NASM, "-f", "bin", "-DOPTION8_PROBE_TIMING=1", "-o", str(path)]
                if fixture:
                    cmd.append("-DOPTION8_WITNESS_FIXTURE=1")
                subprocess.run(cmd+[source], cwd=ROOT, check=True)
                cls.binaries[key, fixture] = path.read_bytes()

    def case(self, probe, present, expected_sites):
        c = {}
        stock, ret, _, base_ports = execute(self.binaries[probe, False], present=present)
        raw, status, events, ports = execute(self.binaries[probe, True], present=present,
                                             witness_fixture=c)
        self.assertEqual((ret, status), (0, 0))
        self.assertEqual(base_ports, ports)
        self.assertIsNotNone(TRAILER.fullmatch(raw[-24:]))
        self.assertEqual(stock[:-24], raw[:-24])  # TIM1 ticks are synthetic and differ.
        rows = witness_rows(c["raw"])
        self.assertEqual([row[0] for row in rows], expected_sites)
        timing = [e for e in events if e in {"fixture_ref", "tick"}]
        sandwich = ["fixture_ref", "tick", "fixture_ref"]
        self.assertEqual(timing, sandwich + ["tick"] + sandwich*(len(rows)-1) + ["tick"])
        refs = [(lo, hi) for _, lo, _, hi in rows]
        self.assertEqual(refs, [(10_000+8*i, 10_004+8*i) for i in range(len(rows))])
        self.assertTrue(all(a[2] < b[2] for a,b in zip(rows, rows[1:])))

    def test_pci_scans_and_present_functions(self):
        # Device 0 exists, so the first two milestones are device/function.
        for present, fn in ((False, 0), (True, 28)):
            with self.subTest(present=present):
                if not present:
                    self.case("pci", False, [1]+[2]*160+[6])
                    continue
                # Derive order from the independent #48 address-hook coverage
                # using the fixed Unicorn fixture's bus-0 BDF inventory.
                bdfs = {0,1,2,8,16,17,18,24,32,40,48,56,64,72,80,88,96,104,
                        112,120,128,136,137,144,152,160,168,176}
                workload = []
                for device in range(160):
                    workload.append(2)
                    if device < 32:
                        workload.extend(3 for bdf in range(device*8, device*8+8) if bdf in bdfs)
                self.assertEqual(workload.count(3), fn)
                self.case("pci", True, [1]+workload+[6])

    def test_cardbus_present_and_absent_paths(self):
        self.case("cardbus", True, [1]+([4]+[5]*16)*2+[6])
        self.case("cardbus", False, [1,4,4,6])

    def test_fixture_requires_emulator_activation_before_any_ports(self):
        for probe in SOURCES:
            fixture = {"arm": False}
            raw, code, events, ports = execute(self.binaries[probe, True],
                                               witness_fixture=fixture)
            self.assertEqual((raw, code, events, ports), (b"", 2, [], []))
            self.assertEqual(witness_rows(fixture["raw"]), [])

    def test_capacity_error_refuses_without_emitting_valid_trailer(self):
        fixture = {"preseed": 256}
        raw, code, events, _ = execute(self.binaries["cardbus", True], witness_fixture=fixture)
        self.assertEqual(code, 3)
        self.assertNotIn("trailer", events)
        self.assertNotIn(b"TIM1", raw)
        with self.assertRaisesRegex(ValueError, "overflow"):
            witness_rows(fixture["raw"])


if __name__ == "__main__":
    unittest.main()
