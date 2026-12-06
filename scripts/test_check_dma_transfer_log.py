from hashlib import sha256
from struct import pack
import unittest

from scripts.check_dma_transfer_log import validate_transfer_log


class TransferLogTests(unittest.TestCase):
    pins = dict(boot="01" * 16, run="02" * 16, map_digest="04" * 32)

    def make(self, ticks=range(10)):
        return b"".join(
            pack("<4sBBHI", b"FDC1", i, i, 0, tick)
            + b"\x01" * 16 + b"\x02" * 16 + b"\x04" * 32
            for i, tick in enumerate(ticks, 1)
        )

    def check(self, blob, *, digest=None, terminal_exit_code=0, **pins):
        return validate_transfer_log(blob, digest=digest or sha256(blob).hexdigest(),
                                     terminal_exit_code=terminal_exit_code, **(self.pins | pins))

    def test_complete_log_and_same_tick(self):
        self.assertEqual(self.check(self.make()), tuple(range(10)))
        self.assertEqual(self.check(self.make([179] * 10)), (179,) * 10)

    def test_truncation_and_trailing_bytes_rejected(self):
        good = self.make()
        for cut in (0, 1, 75, 76, 759):
            with self.subTest(cut=cut), self.assertRaises(ValueError):
                self.check(good[:cut])
        with self.assertRaises(ValueError):
            self.check(good + good[:76])

    def test_rehashed_bad_header_sequence_reserved_or_identity_rejected(self):
        good = self.make()
        for pos in (0, 4, 5, 6, 7, 12, 28, 44):
            changed = bytearray(good)
            changed[76 + pos] ^= 1
            with self.subTest(pos=pos), self.assertRaises(ValueError):
                self.check(bytes(changed))

    def test_invalid_digest_or_separate_pins_rejected(self):
        good = self.make()
        for wrong in (dict(digest="ab" * 32), dict(digest="0" * 64),
                      dict(boot="0" * 32), dict(run="01" * 16),
                      dict(map_digest="03" * 32)):
            with self.subTest(wrong=wrong), self.assertRaises(ValueError):
                self.check(good, **wrong)

    def test_complete_bytes_cannot_override_failed_exit(self):
        good = self.make()
        for code in (None, False, 23, 24):
            with self.subTest(code=code), self.assertRaisesRegex(ValueError, "exit"):
                self.check(good, terminal_exit_code=code)

    def test_regression_and_deadline_rejected(self):
        for final in (0, 180):
            with self.subTest(final=final), self.assertRaisesRegex(ValueError, "clock"):
                self.check(self.make([*range(9), final]))
