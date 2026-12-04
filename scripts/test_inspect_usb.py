"""CLI regression tests using synthetic standard descriptor dumps, never USB."""
import pathlib
import subprocess
import sys
import tempfile
import unittest


INSPECT = sys.argv.pop(1) if __name__ == "__main__" else None
DEVICE = bytes.fromhex("1201000200000040d1070033000200000001")
CONFIG = bytes.fromhex("0902200001010080320904000002ffffff000705830200020007050402000200")


@unittest.skipUnless(INSPECT, "requires path to compiled inspect example")
class UsbCompareTests(unittest.TestCase):
    def compare(self, device=DEVICE, config=CONFIG, speed="high"):
        with tempfile.TemporaryDirectory() as tmp:
            files = []
            for i, data in enumerate((DEVICE, CONFIG, device, config)):
                path = pathlib.Path(tmp, str(i))
                path.write_bytes(data)
                files.append(str(path))
            return subprocess.run(
                [INSPECT, "usb-compare", "high", *files[:2], speed, *files[2:]],
                check=False, text=True, capture_output=True,
            )

    def assert_refused(self, result, detail):
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")
        self.assertIn(detail, result.stderr)

    def test_match_prints_both_directions(self):
        result = self.compare()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("endpoint 83 bulk IN max-packet 512", result.stdout)
        self.assertIn("endpoint 04 bulk OUT max-packet 512", result.stdout)
        self.assertIn("Capture pair agrees", result.stdout)

    def test_receiver_endpoint_drift(self):
        changed = bytearray(CONFIG)
        changed[20] = 0x82
        self.assert_refused(self.compare(config=changed), "byte offset 20")

    def test_raw_bytes_outside_parsed_profile_still_matter(self):
        changed = bytearray(CONFIG)
        changed[8] ^= 1  # bMaxPower is not used by Configuration::parse.
        self.assert_refused(self.compare(config=changed), "byte offset 8")

    def test_release_and_identity(self):
        changed = bytearray(DEVICE)
        changed[12] += 1
        self.assert_refused(self.compare(device=changed), "byte offset 12")
        changed[10] += 1
        self.assert_refused(self.compare(device=changed), "WrongId")

    def test_truncation_and_wrong_speed(self):
        self.assert_refused(self.compare(config=CONFIG[:-1]), "second capture")
        self.assert_refused(self.compare(speed="full"), "second capture")
        self.assert_refused(self.compare(speed="low"), "USB speed must be full or high")


if __name__ == "__main__":
    unittest.main()
