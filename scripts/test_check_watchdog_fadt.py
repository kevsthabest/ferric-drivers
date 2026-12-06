import hashlib
import struct
import unittest

from scripts.check_watchdog_fadt import inspect_fadt


def checksum(t):
    t[9] = 0
    t[9] = (-sum(t)) & 255
    return bytes(t)


def fadt(*, rev=1, length=116, legacy=0x480, flags=0, timer_len=4, gas=None):
    t = bytearray(length)
    struct.pack_into("<4sIB", t, 0, b"FACP", length, rev)
    struct.pack_into("<I", t, 76, legacy)
    t[91] = timer_len
    struct.pack_into("<I", t, 112, flags)
    if gas is not None:
        struct.pack_into("<BBBBQ", t, 208, *gas)
    return checksum(t)


def inspect(data):
    return inspect_fadt(data, hashlib.sha256(data).hexdigest())


class WatchdogFadtTests(unittest.TestCase):
    def test_legacy_only_yields_a_candidate_not_qualification(self):
        got = inspect(fadt())
        self.assertEqual(got["system_io_base"], 0x480)
        self.assertEqual(got["counter_bits"], 24)
        self.assertEqual(got["nominal_hz"], 3_579_545)
        self.assertIs(got["hardware_qualified"], False)

    def test_extended_only_and_legacy_agreement(self):
        for legacy in [0, 0x480]:
            with self.subTest(legacy=legacy):
                got = inspect(fadt(rev=3, length=244, legacy=legacy, flags=1 << 8,
                                   gas=(1, 32, 0, 3, 0x480)))
                self.assertEqual((got["address_source"], got["counter_bits"]), ("extended", 32))

    def test_blank_extended_descriptor_can_use_pinned_legacy(self):
        got = inspect(fadt(rev=3, length=244))
        self.assertEqual(got["address_source"], "legacy")

    def test_reject_conflict_and_unsupported_extended_forms_even_if_legacy_looks_good(self):
        for gas in [(1, 32, 0, 3, 0x484), (0, 32, 0, 3, 0x480), (1, 24, 0, 3, 0x480),
                    (1, 32, 1, 3, 0x480), (1, 32, 0, 2, 0x480), (1, 32, 0, 3, 0)]:
            with self.subTest(gas=gas), self.assertRaises(ValueError):
                inspect(fadt(rev=3, length=244, gas=gas))

    def test_reject_absent_unaligned_out_of_range_and_reduced_hardware(self):
        for data in [fadt(legacy=0), fadt(legacy=0x481), fadt(legacy=0x10000),
                     fadt(timer_len=0), fadt(timer_len=3), fadt(flags=1 << 20)]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                inspect(data)

    def test_size_header_checksum_and_pin_are_each_mandatory(self):
        original = fadt()
        bad_checksum = bytearray(original)
        bad_checksum[10] ^= 1
        bad_signature = bytearray(original)
        bad_signature[:4] = b"DSDT"
        for data in [original[:-1], original + b"\x00", bytes(bad_checksum),
                     checksum(bad_signature), fadt(rev=3, length=217),
                     fadt(rev=1, length=244), fadt(rev=0), b"\x00" * 4097]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                inspect(data)
        for wrong_pin in ["", "a" * 64, "z" * 64, None]:
            with self.subTest(pin=wrong_pin), self.assertRaises(ValueError):
                inspect_fadt(original, wrong_pin)


if __name__ == "__main__":
    unittest.main()
