import hashlib
import struct
import unittest

from scripts.memreh_evidence import make_request, validate_result

BOOT = "b3" * 16
FRAME = 0x152000
LINEAR = 0xF840D000
OWNER = ('{"boot_id":"' + BOOT + '","base":1384448,"size":4096}\r\n').encode("ascii")
OBS = (LINEAR, FRAME | 0x603, FRAME, LINEAR, FRAME | 0x663, FRAME)
RESULT = struct.pack("<4s16s6I", b"MRE1", bytes.fromhex(BOOT), *OBS)


def digest(data):
    return hashlib.sha256(data).hexdigest()


class MemrehProtocolTests(unittest.TestCase):
    def check(self, result=RESULT, **override):
        return validate_result(**{
            **dict(expected_boot=BOOT, owner_bytes=OWNER, trusted_owner_sha256=digest(OWNER),
                   result_bytes=result, trusted_result_sha256=digest(result)), **override})

    def test_request_is_exact_and_uses_owner_only(self):
        raw = make_request(expected_boot=BOOT, owner_bytes=OWNER, trusted_owner_sha256=digest(OWNER))
        self.assertEqual(raw, b"MRQ1\x00\x20\x15\x00" + bytes.fromhex(BOOT))

    def test_good_result_and_pte_accessed_dirty_drift(self):
        self.assertEqual(tuple(x["pte"] for x in self.check()), (FRAME | 0x603, FRAME | 0x663))

    def test_bad_format_stale_boot_empty_partial_and_excess_refuse(self):
        for raw in [b"", RESULT[:-1], RESULT + b"x", b"MRQ1" + RESULT[4:],
                    RESULT[:4] + bytes(16) + RESULT[20:]]:
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                self.check(raw)

    def test_hash_failure_refuses_before_binding(self):
        with self.assertRaisesRegex(ValueError, "digest"):
            self.check(trusted_result_sha256=digest(b"other"))

    def test_consistent_frame_substitution_and_user_bit_refuse(self):
        for frame, flags in [(FRAME + 4096, 0x603), (FRAME, 0x607)]:
            record = struct.pack("<4s16s6I", b"MRE1", bytes.fromhex(BOOT),
                                 *(LINEAR, frame | flags, frame) * 2)
            with self.assertRaises(ValueError):
                self.check(record)
