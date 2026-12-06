from copy import deepcopy
import unittest

from scripts.check_dma_fixture_map import validate_prepared_map


class FixtureMapTests(unittest.TestCase):
    def setUp(self):
        self.boot = "1" * 32
        self.run_id = "a" * 32
        self.order = dict(base=0x10000, size=0x1000, regions=[
            dict(role="guard", start=0x10000, size=0x40),
            dict(role="descriptor", start=0x10040, size=0x40),
            dict(role="descriptor", start=0x10080, size=0x40),
            dict(role="payload", start=0x100C0, size=0x0800),
            dict(role="guard", start=0x108C0, size=0x0740),
        ], descriptors=[
            dict(start=0x10040, next=0x10080, payload=0x100C0, length=128),
            dict(start=0x10080, next=0, payload=0x100C0, length=64),
        ])
        self.report = dict(deepcopy(self.order), version=1, boot_id=self.boot,
                           run_id=self.run_id, phase="prepared", mastering=False,
                           engine_started=False, whole_boot_lock=True)

    def check(self):
        validate_prepared_map(self.order, self.report, boot_id=self.boot, run_id=self.run_id)

    def test_matches_exact_pins_regardless_of_list_order(self):
        self.check()
        self.report["regions"].reverse()
        self.report["descriptors"].reverse()
        self.check()

    def test_wrong_session_or_unsafe_state_refused(self):
        original = self.report.copy()
        for key, value in [("boot_id", "2" * 32), ("run_id", "b" * 32),
                           ("mastering", True), ("engine_started", True),
                           ("whole_boot_lock", False), ("whole_boot_lock", 1),
                           ("phase", "finished"), ("version", True)]:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                self.report = dict(original, **{key: value})
                self.check()

    def test_all_zero_expected_identity_refused_even_when_report_matches(self):
        for field in ("boot_id", "run_id"):
            expected = dict(boot_id=self.boot, run_id=self.run_id)
            expected[field] = "0" * 32
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "identifier"):
                validate_prepared_map(self.order, dict(self.report, **expected), **expected)

    def test_allocation_mismatch_and_overflow_refused(self):
        original = self.report.copy()
        for change in [dict(base=0x11000), dict(size=0x2000),
                       dict(base=0xFFFFF000, size=0x2000), dict(size=True)]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.report = dict(original, **change)
                self.check()

    def test_overlap_and_hole_refused(self):
        for size in [0x3F, 0x41]:
            with self.subTest(size=size), self.assertRaises(ValueError):
                self.report["regions"][0]["size"] = size
                self.check()

    def test_guard_location_cannot_be_redefined_by_report(self):
        self.report["regions"][3]["size"] += 0x40
        self.report["regions"][4]["start"] += 0x40
        self.report["regions"][4]["size"] -= 0x40
        with self.assertRaises(ValueError):
            self.check()

    def test_descriptor_cannot_target_guard_or_cross_payload_end(self):
        original = self.report["descriptors"][0].copy()
        for change in [dict(payload=0x108C0), dict(length=0x801),
                       dict(next=0x100C0), dict(start=0x10080), dict(length=True)]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.report["descriptors"][0] = dict(original, **change)
                self.check()

    def test_even_in_bounds_descriptor_changes_are_refused(self):
        self.report["descriptors"][0]["length"] += 1
        with self.assertRaisesRegex(ValueError, "targets differ"):
            self.check()

    def test_missing_and_unexpected_fields_refused(self):
        del self.report["mastering"]
        with self.assertRaises(ValueError):
            self.check()
        self.report["mastering"] = False
        self.report["unexpected"] = True
        with self.assertRaises(ValueError):
            self.check()


if __name__ == "__main__":
    unittest.main()
