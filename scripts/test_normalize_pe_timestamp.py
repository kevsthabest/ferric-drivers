import io
import struct
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

from scripts.normalize_pe_timestamp import main, normalize_pe_timestamp


class NormalizePeTimestampTests(unittest.TestCase):
    def fixture(self, timestamp: int) -> bytes:
        data = bytearray(256)
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 0x3C, 0x80)
        data[0x80:0x84] = b"PX\0\0"
        struct.pack_into("<I", data, 0x88, timestamp)
        return bytes(data)

    def test_sets_only_coff_timestamp_and_is_idempotent(self) -> None:
        original = self.fixture(0x12345678)
        normalized = normalize_pe_timestamp(original, 1795132800)
        self.assertEqual(struct.unpack_from("<I", normalized, 0x88)[0], 1795132800)
        self.assertEqual(normalize_pe_timestamp(normalized, 1795132800), normalized)
        self.assertEqual(normalized[:0x88], original[:0x88])
        self.assertEqual(normalized[0x8C:], original[0x8C:])

    def test_rejects_non_jlm_signature(self) -> None:
        invalid = bytearray(self.fixture(0))
        invalid[0x80:0x84] = b"PE\0\0"
        with self.assertRaisesRegex(ValueError, "PX-patched"):
            normalize_pe_timestamp(bytes(invalid), 0)

    def test_rejects_out_of_range_timestamp(self) -> None:
        with self.assertRaisesRegex(ValueError, "outside the PE COFF field"):
            normalize_pe_timestamp(self.fixture(0), 0x1_0000_0000)

    def test_invalid_second_input_does_not_rewrite_first(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            valid = Path(tmp) / "valid.jlm"
            invalid = Path(tmp) / "invalid.jlm"
            original = self.fixture(0x12345678)
            valid.write_bytes(original)
            invalid.write_bytes(b"invalid")
            with patch.dict("os.environ", {"SOURCE_DATE_EPOCH": "0"}):
                with redirect_stderr(io.StringIO()):
                    self.assertEqual(main([str(valid), str(invalid)]), 1)
                self.assertEqual(valid.read_bytes(), original)
                self.assertEqual(invalid.read_bytes(), b"invalid")

                other = Path(tmp) / "other.jlm"
                other.write_bytes(self.fixture(0x11223344))
                self.assertEqual(main([str(valid), str(other)]), 0)
                self.assertEqual(valid.read_bytes(), self.fixture(0))
                self.assertEqual(other.read_bytes(), self.fixture(0))


if __name__ == "__main__":
    unittest.main()
