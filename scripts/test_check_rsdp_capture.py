import hashlib
import struct
import unittest

from scripts.check_rsdp_capture import inspect_rsdp


def capture(*, address=0x9FC20, rsdt=0x1FF000, xsdt=0, revision=0, length=36):
    rsdp = bytearray(b"RSD PTR \0FERRIC" + bytes([revision]) + struct.pack("<I", rsdt))
    rsdp[8] = (-sum(rsdp)) & 255
    if revision >= 2:
        rsdp.extend(struct.pack("<IQBBBB", length, xsdt, 0, 0, 0, 0))
        rsdp[32] = (-sum(rsdp)) & 255
    return b"RSD1" + struct.pack("<I", address) + rsdp


def inspect(blob):
    return inspect_rsdp(blob, hashlib.sha256(blob).hexdigest())


class RsdpCaptureTests(unittest.TestCase):
    def test_legacy_pointer_in_ebda_or_bios_window(self):
        for address in (0x9FC20, 0xFFFE0):
            got = inspect(capture(address=address))
            self.assertEqual((got["rsdp_physical"], got["rsdt"], got["xsdt"]),
                             (address, 0x1FF000, 0))

    def test_extended_xsdt_can_be_reported_without_dereferencing_it(self):
        got = inspect(capture(revision=2, rsdt=0, xsdt=0x100001000))
        self.assertEqual((got["revision"], got["rsdt"], got["xsdt"]), (2, 0, 0x100001000))

    def test_refuses_out_of_range_unaligned_and_crossing_records(self):
        for blob in (capture(address=0x70000), capture(address=0xA0000),
                     capture(address=0xE0001), capture(address=0xFFFF0),
                     capture(address=0xFFFE0, revision=2, xsdt=0x100000)):
            with self.subTest(blob=blob), self.assertRaisesRegex(ValueError, "firmware ranges"):
                inspect(blob)

    def test_checksums_must_be_valid_even_when_digest_matches(self):
        for offset in (8, 16, 40):
            blob = bytearray(capture(revision=2, xsdt=0x100000))
            blob[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaisesRegex(ValueError, "checksum"):
                inspect(bytes(blob))

    def test_refuses_digest_mismatch_empty_root_and_bad_lengths(self):
        with self.assertRaisesRegex(ValueError, "independent digest"):
            inspect_rsdp(capture(), "f" * 64)
        with self.assertRaisesRegex(ValueError, "root table pointer"):
            inspect(capture(rsdt=0))
        for blob in (capture()[:-1], capture(revision=1),
                     capture(revision=2, length=38, xsdt=0x100000)):
            with self.subTest(blob=blob), self.assertRaises(ValueError):
                inspect(blob)
