import struct
import unittest

from scripts.check_gate_d_mmio import Refusal, audit
from scripts.decode_gate_d_capture import decode


def log(record):
    return b"GATEDMM: record=" + record.hex().upper().encode() + b"\r\n"


def synthetic():
    return struct.pack(
        "<4sIII12sIIQQQ16Q4I",
        b"GD01", 0x00570005, 0x06B1, 0x00031020, b"GenuineIntel",
        0x80000001, 0, 0x0007040600070406, 0x508, 0x806,
        0x10000006, 0, *([0] * 14),
        0x00200007, 0xF7D04417, 0x00201007, 0xF7D04617,
    )


class GateDCaptureTest(unittest.TestCase):
    def test_record_roundtrips_to_the_existing_audit(self):
        evidence = decode(log(synthetic()))
        self.assertEqual(evidence["variable_mtrrs"][0]["base"], "0x0000000010000006")
        self.assertEqual(evidence["variable_mtrrs"][-1]["mask"], "0x0000000000000000")
        self.assertEqual(evidence["mappings"]["resident"]["pde"], "0x00200007")
        self.assertEqual(evidence["mappings"]["single_page"]["pte"], "0xf7d04617")
        self.assertEqual(audit(evidence)["mappings"]["resident"]["effective_type"], "UC")

    def test_no_partial_multiple_or_wrong_version_record(self):
        good = log(synthetic())
        for raw in (b"", good[:-3], good + good, log(b"GD02" + synthetic()[4:])):
            with self.subTest(length=len(raw)), self.assertRaises(ValueError):
                decode(raw)

    def test_unexpected_count_is_not_silently_truncated(self):
        raw = bytearray(synthetic())
        raw[44] = 7
        with self.assertRaisesRegex(ValueError, "MTRR count"):
            decode(log(raw))

    def test_converter_does_not_turn_a_bad_pde_into_a_pass(self):
        raw = bytearray(synthetic())
        struct.pack_into("<I", raw, 188, 0x00200087)
        with self.assertRaises(Refusal):
            audit(decode(log(raw)))
