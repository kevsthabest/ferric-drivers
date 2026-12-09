import unittest

from scripts import check_cardbus_prepared as check


def record(bdf, fields):
    words = [0] * 64
    for index, value in fields.items():
        words[index] = value
    header = f"PCI BDF={bdf[0]:02X}:{bdf[1]:02X}.{bdf[2]:02X}"
    rows = [f"{4*i:02X}:" + "".join(f" {word:08X}" for word in words[i:i+4])
            for i in range(0, 64, 4)]
    return [header, *rows]


def capture(*devices):
    lines = [check.BEGIN, *(line for bdf, words in devices for line in record(bdf, words)),
             check.END]
    return ("\r\n".join(lines) + "\r\n").encode("ascii")


class PreparedCaptureTests(unittest.TestCase):
    def setUp(self):
        self.bridge = {0: 0x06171179, 1: 0xA2100002, 2: 0x06070032, 3: 0x00020000, 6: 0x00020200}
        self.child = {0: 0x001A168C, 1: 0x02900002, 2: 0x02000001, 3: 0,
                      11: 0x3B081186}
        self.sibling = {0: 0xFF96168C, 1: 0x04800000}

    def encoded(self, extra=()):
        return capture((check.BRIDGE, self.bridge), (check.CHILD, self.child), *extra)

    def test_accepts_memory_only_and_optional_disabled_sibling(self):
        self.assertEqual(check.verify_memory_only(self.encoded()), "prepared-memory-only")
        self.assertEqual(check.verify_memory_only(self.encoded([(check.SIBLING, self.sibling)])),
                         "prepared-memory-only")

    def test_rejects_absent_or_relocated_child(self):
        for extra in [(), (((3, 0, 0), self.child),)]:
            with self.subTest(extra=extra), self.assertRaisesRegex(ValueError, "pinned path"):
                check.verify_memory_only(capture((check.BRIDGE, self.bridge), *extra))

    def test_rejects_mastering_io_and_missing_memory_decode(self):
        for device in [self.bridge, self.child]:
            original = device[1]
            for command in [0, 3, 6, 7]:
                with self.subTest(device=device[0], command=command), self.assertRaisesRegex(
                        ValueError, "memory-only"):
                    device[1] = (original & 0xffff0000) | command
                    check.verify_memory_only(self.encoded())
            device[1] = original

    def test_rejects_different_routing_subsystem_or_duplicate_card(self):
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            check.verify_memory_only(self.encoded([((3, 0, 0), self.child)]))
        self.bridge[6] = 0x00030300
        with self.assertRaisesRegex(ValueError, "routing"):
            check.verify_memory_only(self.encoded())
        self.bridge[6] = 0x00020200
        self.child[11] ^= 0x10000
        with self.assertRaisesRegex(ValueError, "pinned path"):
            check.verify_memory_only(self.encoded())

    def test_rejects_unexpected_sibling(self):
        for field, value in [(0, 0x0042168C), (1, 4)]:
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "sibling"):
                check.verify_memory_only(self.encoded([(check.SIBLING,
                    {**self.sibling, field: value})]))

    def test_rejects_incomplete_or_duplicate_capture(self):
        raw = self.encoded()
        for malformed in [raw[:-1], raw[:-18], raw.replace(b"10:", b"00:"),
                          self.encoded([(check.CHILD, self.child)])]:
            with self.subTest(capture=malformed[:20]), self.assertRaises(ValueError):
                check.verify_memory_only(malformed)


if __name__ == "__main__":
    unittest.main()
