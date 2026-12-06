from hashlib import sha256
import unittest
from scripts.check_ddbscan import inspect_ddbscan

ABSENT = b"DDB1 FD01=0 FD07=0 FD09=0 FD0A=0 FD0B=0\r\n"


def check(raw, rc):
    return inspect_ddbscan(raw, expected_sha256=sha256(raw).hexdigest(), exit_code=rc)


class DdbScanTests(unittest.TestCase):
    def test_zeroes_only_describe_visibility(self):
        self.assertEqual(check(ABSENT, 0)["visible"], ())
        self.assertFalse(check(ABSENT, 0)["cold_recovery_verified"])

    def test_every_identity_is_independently_reported(self):
        for ident in ("FD01", "FD07", "FD09", "FD0A", "FD0B"):
            tag = ident.encode() + b"=0"
            with self.subTest(ident=ident):
                self.assertEqual(check(ABSENT.replace(tag, tag[:-1] + b"1"), 1)["visible"], (ident,))

    def test_wrong_order_or_duplicate_field_refuses(self):
        for raw in (ABSENT.replace(b"FD0B", b"FD0A"), ABSENT.replace(b"FD01", b"FD10"), ABSENT[:-1]):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                check(raw, 0)

    def test_exit_and_digest_are_independent_requirements(self):
        for rc in (False, 1, 2, 24):
            with self.subTest(rc=rc), self.assertRaisesRegex(ValueError, "exit"):
                check(ABSENT, rc)
        with self.assertRaisesRegex(ValueError, "digest"):
            inspect_ddbscan(ABSENT, expected_sha256="e"*64, exit_code=0)
