import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import check_gate_d_resources as checker


def fixture(relocated=False):
    context = {"platform": checker.PLATFORM, "profile": 8,
               "boot_id": "synthetic-profile8", "pci_sha256": "a" * 64}
    bars = {"audio": 0xF7EFF000, "ethernet_mmio": 0xF7EFE000,
            "ethernet_flash": 0xF7EC0000, "ohci0": 0xF7EBF000,
            "ohci1": 0xF7EBE000, "ehci": 0xF7EBDF00, "sd": 0xF7EBDC00}
    if relocated:
        bars.update(ethernet_mmio=0xD7EFE000, ethernet_flash=0x97EC0000,
                    ohci0=0xB7EBF000, ohci1=0xB7EBE000, ehci=0xB7EBDF00,
                    sd=0xB7EBDC00)
    return {"schema": 1,
            "pci": {"context": context, "agp_bar0": 0xB0000008 if relocated else 0xF0000008,
                    "agp_bc": 8, "bars": bars},
            "firmware": {"context": dict(context), "source": "evaluated-pnp0c01",
                         "reserved": [{"base": 0, "length": 0xA0000},
                                      {"base": 0xFFE00000, "length": 0x200000}]}}


class ResourceTests(unittest.TestCase):
    def test_original_and_relocated(self):
        for relocated in (False, True):
            with self.subTest(relocated=relocated):
                self.assertEqual(checker.validate(fixture(relocated)), "consistent-only")

    def test_missing_and_wrong_source(self):
        for key, value in (("reserved", []), ("source", "e820")):
            r = fixture()
            r["firmware"][key] = value
            with self.subTest(key=key), self.assertRaises(checker.Refusal):
                checker.validate(r)
        r = fixture()
        del r["firmware"]
        with self.assertRaises(checker.Refusal):
            checker.validate(r)

    def test_boot_capture_and_platform(self):
        for key, value in (("boot_id", "other"), ("pci_sha256", "b" * 64),
                           ("profile", 6), ("platform", "other")):
            r = fixture()
            r["firmware"]["context"][key] = value
            with self.subTest(key=key), self.assertRaises(checker.Refusal):
                checker.validate(r)

    def test_byte_boundary_and_reservation_conflict(self):
        r = fixture(True)
        r["firmware"]["reserved"].append({"base": 0xF7E01000, "length": 1})
        self.assertEqual(checker.validate(r), "consistent-only")
        r["firmware"]["reserved"][-1]["base"] -= 1
        with self.assertRaisesRegex(checker.Refusal, "CardBus socket: overlaps"):
            checker.validate(r)

    def test_reject_cardbus_and_peer_conflicts(self):
        for address in (0xF7D00000, 0xB7EBE000):
            r = fixture(True)
            r["pci"]["bars"]["ohci0"] = address
            with self.subTest(address=address), self.assertRaisesRegex(checker.Refusal, "overlaps"):
                checker.validate(r)

    def test_agp_encoding_and_root(self):
        for key, value in (("agp_bc", 4), ("agp_bar0", 0x40000008)):
            r = fixture(True)
            r["pci"][key] = value
            with self.subTest(key=key), self.assertRaises(checker.Refusal):
                checker.validate(r)

    def test_overflow_invalid_encoding_alignment_and_missing_endpoint(self):
        r = fixture()
        r["firmware"]["reserved"].append({"base": 0xFFFFFFFF, "length": 2})
        with self.assertRaisesRegex(checker.Refusal, "overflowing"):
            checker.validate(r)
        for invalid in (0xB7EBF004, 0xB7EBF010, True):
            r = fixture(True)
            r["pci"]["bars"]["ohci0"] = invalid
            with self.subTest(invalid=invalid), self.assertRaises(checker.Refusal):
                checker.validate(r)
        r = fixture()
        del r["pci"]["bars"]["sd"]
        with self.assertRaises(checker.Refusal):
            checker.validate(r)

    def test_duplicate_oversize_and_malformed_json(self):
        for raw in (b'{"schema":1,"schema":1}', b"x" * (checker.MAX_BYTES + 1),
                    b"\xff", b"{"):
            with self.subTest(size=len(raw)), self.assertRaises(ValueError):
                checker.parse(raw)

    def test_cli_refuses_with_nonzero_exit(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "evidence.json"
            def invoke(value):
                path.write_text(json.dumps(value), encoding="utf-8")
                return subprocess.run([sys.executable, checker.__file__, path],
                                      capture_output=True, check=False, text=True)
            good = fixture(True)
            ok = invoke(good)
            self.assertEqual((ok.returncode, ok.stdout.strip()), (0, "consistent-only"))
            bad = copy.deepcopy(good)
            bad["firmware"]["reserved"] = []
            refused = invoke(bad)
            self.assertEqual(refused.returncode, 1)
            self.assertIn("refused: ", refused.stderr)
            self.assertEqual(refused.stdout, "")


if __name__ == "__main__":
    unittest.main()
