import hashlib
import json
import unittest

from scripts.check_jemm_fixture_binding import read_boot_owner, validate_binding, validate_boot_binding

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

    def test_refuses_all_zero_nonce_even_on_direct_entry(self):
        zero = "0" * 32
        with self.assertRaisesRegex(ValueError, "boot"):
            self.validate(expected_boot=zero, reservation={**RESERVATION, "boot_id": zero},
                          before={**BEFORE, "boot_id": zero}, after={**AFTER, "boot_id": zero})

    def test_refuses_non_numeric_unaligned_and_out_of_range_pins(self):
        for base in (False, 0, BASE + 1, 1 << 32, str(BASE)):
            with self.subTest(base=base), self.assertRaises(ValueError):
                self.validate(order_base=base)

class BootBindingTests(unittest.TestCase):
    def validate(self, *, owner=None, trusted=None, **override):
        if owner is None:
            owner = json.dumps(RESERVATION).encode("ascii")
        if trusted is None:
            trusted = hashlib.sha256(owner).hexdigest()
        validate_boot_binding(**{
            **dict(expected_boot=BOOT, owner_bytes=owner, trusted_owner_sha256=trusted,
                   before=BEFORE, after=AFTER), **override})

    def test_accepts_independent_boot_owner_record(self):
        # Canonical bytes of the owner format, with no fixture observations.
        owner_bytes = (f'{{"boot_id":"{BOOT}","base":{BASE},"size":4096}}\n').encode("ascii")
        self.assertEqual(read_boot_owner(expected_boot=BOOT, owner_bytes=owner_bytes,
                                         trusted_owner_sha256=hashlib.sha256(owner_bytes).hexdigest()),
                         RESERVATION)
        self.validate(owner=owner_bytes)

    def test_refuses_consistent_fixture_repin(self):
        forged = {**BEFORE, "pte": PTE + 4096, "translated": BASE + 4096}
        with self.assertRaises(ValueError):
            self.validate(before=forged, after=forged)

    def test_refuses_tampered_or_stale_owner_receipt(self):
        stale = json.dumps({**RESERVATION, "boot_id": "b" * 32}).encode("ascii")
        with self.assertRaisesRegex(ValueError, "digest"):
            self.validate(owner=stale, trusted=hashlib.sha256(b"original").hexdigest())
        with self.assertRaisesRegex(ValueError, "boot"):
            self.validate(owner=stale)

    def test_refuses_duplicate_or_nonnumeric_address(self):
        duplicate = ('{"boot_id":"' + BOOT + '","base":1,"base":' + str(BASE)
                     + ',"size":4096}').encode("ascii")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.validate(owner=duplicate)
        with self.assertRaises(ValueError):
            self.validate(owner=json.dumps({**RESERVATION, "base": str(BASE)}).encode("ascii"))
