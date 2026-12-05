import unittest

from scripts.check_jemm_fixture_binding import validate_binding

BOOT = "a" * 32
BASE = 0x1234000
LINEAR = 0xF8400000
RESERVATION = dict(boot_id=BOOT, base=BASE, size=4096)
PTE = BASE | 0x603
BEFORE = dict(boot_id=BOOT, linear=LINEAR, pte=PTE, translated=BASE)
AFTER = {**BEFORE, "pte": PTE | 0x060}


class BindingTests(unittest.TestCase):
    def validate(self, **override):
        validate_binding(**{
            **dict(expected_boot=BOOT, order_base=BASE, reservation=RESERVATION,
                   before=BEFORE, after=AFTER), **override})

    def test_accepts_accessed_dirty_drift_only(self):
        self.validate()

    def test_refuses_missing_or_relabelled_reservation(self):
        for reservation in (None, BEFORE, {**RESERVATION, "boot_id": "b" * 32},
                            {**RESERVATION, "base": BASE + 4096},
                            {**RESERVATION, "size": 8192}):
            with self.subTest(reservation=reservation), self.assertRaises(ValueError):
                self.validate(reservation=reservation)

    def test_refuses_wrong_bits_and_bad_address(self):
        for bit in (0x001, 0x002, 0x004, 0x008, 0x010, 0x080, 0x100,
                    0x200, 0x400, 0x800, 0x1000, 1 << 32):
            with self.subTest(bit=bit), self.assertRaises(ValueError):
                self.validate(after={**AFTER, "pte": AFTER["pte"] ^ bit})

    def test_refuses_translation_linear_or_boot_drift(self):
        for change in (dict(translated=BASE + 4096), dict(linear=LINEAR + 4096),
                       dict(boot_id="b" * 32)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.validate(after={**AFTER, **change})

    def test_refuses_non_numeric_unaligned_and_out_of_range_pins(self):
        for base in (False, 0, BASE + 1, 1 << 32, str(BASE)):
            with self.subTest(base=base), self.assertRaises(ValueError):
                self.validate(order_base=base)
