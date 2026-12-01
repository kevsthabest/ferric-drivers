#!/usr/bin/env python3
"""Round-trip tests for the CRASHLOG v1 record format.

The builder and parser in tools/crashlog_parse.py must agree exactly,
and the parser must reject torn/corrupt slots without losing the rest
of the ring. The asm implementations (recorder JLM, DOS reader) are
cross-checked against this same layout by the QEMU smoke, not here.
"""

import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import crashlog_parse as cp


def sample_regs():
    return {
        "EDI": 0x11111111, "ESI": 0x22222222, "EBP": 0x33333333,
        "EBX": 0x44444444, "EDX": 0x55555555, "ECX": 0x66666666,
        "EAX": 0x77777777, "INT": 0x0C, "ERROR": 0x00000000,
        "EIP": 0x0000025A, "CS": 0x04D8, "EFLAGS": 0x00010202,
        "ESP": 0x0000080A, "SS": 0x03A9, "ES": 0x03A9, "DS": 0x03A9,
        "FS": 0x0000, "GS": 0x0000, "CR0": 0x80000013,
        "CR2": 0x00000000, "CR4": 0x00000000,
    }


class RecordRoundTrip(unittest.TestCase):
    def test_round_trip_all_fields(self):
        stack = bytes(range(192))
        raw = cp.build_record(
            sequence=41, exception=0x0C, error=0, flags=cp.FLAG_EDD,
            rtc=bytes([0x05, 0x04, 0x03, 0x02, 0x30, 0x11, 0x26, 0x20]),
            regs=sample_regs(), csip_bytes=bytes(range(16)),
            stack=stack, tag=b"B5A6",
        )
        rec = cp.parse_record(raw)
        self.assertIsNotNone(rec)
        self.assertTrue(rec["valid"])
        self.assertEqual(rec["sequence"], 41)
        self.assertEqual(rec["exception"], 0x0C)
        self.assertEqual(rec["flags"], cp.FLAG_EDD)
        self.assertEqual(rec["regs"], sample_regs())
        self.assertEqual(rec["csip_bytes"], bytes(range(16)))
        self.assertEqual(rec["stack"], stack)
        self.assertEqual(rec["tag"][:4], b"B5A6")
        self.assertEqual(rec["rtc"]["day"], 0x30)
        self.assertTrue(all(v == 0 for v in rec["instr"].values()))

    def test_layout_constants(self):
        # The layout the asm mirrors: pin the offsets that everything
        # else is derived from.
        self.assertEqual(cp.RECORD_SIZE, 512)
        self.assertEqual(cp.RING_SIZE, 32768)
        self.assertEqual(cp.OFF_REGS + 84, cp.OFF_CSIP_BYTES)
        self.assertEqual(cp.OFF_CSIP_BYTES + 16, cp.OFF_STACK)
        self.assertEqual(cp.OFF_STACK + 192, cp.OFF_TAG)
        self.assertEqual(cp.OFF_TAG + 16, cp.OFF_INSTR)
        self.assertEqual(cp.OFF_CRC + 2, cp.OFF_TAIL)
        self.assertEqual(cp.OFF_TAIL + 2, cp.RECORD_SIZE)
        self.assertEqual(cp.RESERVED_SIZE, 172)

    def test_empty_slot_is_none(self):
        self.assertIsNone(cp.parse_record(bytes(512)))

    def test_crc_detects_single_bit_flip(self):
        raw = bytearray(cp.build_record(sequence=1, exception=6))
        raw[0x100] ^= 0x01
        rec = cp.parse_record(bytes(raw))
        self.assertIsNotNone(rec)
        self.assertFalse(rec["valid"])

    def test_torn_record_bad_tail(self):
        raw = bytearray(cp.build_record(sequence=1, exception=6))
        raw[cp.OFF_TAIL] = 0
        raw[cp.OFF_TAIL + 1] = 0
        rec = cp.parse_record(bytes(raw))
        self.assertFalse(rec["valid"])


class RingBehaviour(unittest.TestCase):
    def make_ring(self, seqs):
        ring = bytearray(cp.RING_SIZE)
        for i, seq in enumerate(seqs):
            slot = seq % cp.RING_RECORDS
            ring[slot * 512:(slot + 1) * 512] = cp.build_record(
                sequence=seq, exception=0x0C, regs=sample_regs())
        return bytes(ring)

    def test_ring_sorted_by_sequence(self):
        ring = self.make_ring([0, 1, 2, 3])
        recs = cp.parse_ring(ring)
        self.assertEqual([r["sequence"] for r in recs], [0, 1, 2, 3])

    def test_ring_wraparound_keeps_newest_window(self):
        # 70 records written into 64 slots: sequences 0..5 overwritten.
        ring = self.make_ring(list(range(70)))
        recs = cp.parse_ring(ring)
        self.assertEqual(len(recs), 64)
        self.assertEqual(recs[0]["sequence"], 6)
        self.assertEqual(recs[-1]["sequence"], 69)

    def test_one_torn_slot_does_not_hide_others(self):
        ring = bytearray(self.make_ring([10, 11, 12]))
        ring[11 * 512 + 0x40] ^= 0xFF  # corrupt slot holding seq 11
        recs = cp.parse_ring(bytes(ring))
        self.assertEqual([r["sequence"] for r in recs], [10, 12])

    def test_wrong_ring_size_rejected(self):
        with self.assertRaises(ValueError):
            cp.parse_ring(b"\x00" * 100)


class CrcKnownAnswer(unittest.TestCase):
    def test_ccitt_false_check_value(self):
        # CRC-16/CCITT-FALSE of ASCII "123456789" is 0x29B1.
        self.assertEqual(cp.crc16_ccitt(b"123456789"), 0x29B1)


if __name__ == "__main__":
    unittest.main()
