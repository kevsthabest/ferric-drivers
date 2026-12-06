import hashlib
import json
import unittest

from scripts.check_watchdog_trace import inspect_trace
from scripts.test_check_watchdog_fadt import fadt

digest = lambda raw: hashlib.sha256(raw).hexdigest()


class WatchdogTraceTests(unittest.TestCase):
    def setUp(self):
        self.table = fadt()
        self.params = dict(table=self.table, fadt_sha256=digest(self.table),
                           boot="ab" * 16, reference="de" * 32,
                           max_gap_ns=1_000_001_000, max_bracket_ns=1000, error_ppm=0)
        self.trace = dict(kind="acpi_pm_sample_trace_v1", boot=self.params["boot"],
                          reference_sha256=self.params["reference"], fadt_sha256=digest(self.table),
                          samples=[])
        for i in range(3):
            self.trace["samples"].append(dict(seq=i, before_ns=i * 10**9, after_ns=i * 10**9 + 1000,
                                              counter=(16_000_000 + i * 3_579_545) % (1 << 24)))

    def result(self, raw=None, **overrides):
        if raw is None:
            raw = json.dumps(self.trace).encode()
        return inspect_trace(raw, **(self.params | {"trace_sha256": digest(raw)} | overrides))

    def test_wrap_crossing_is_consistent_not_qualification(self):
        r = self.result()
        self.assertEqual((r["intervals"], r["wrap_crossings"], r["total_ticks"]),
                         (2, 1, 7_159_090))
        self.assertFalse(r["hardware_qualified"])
        self.assertFalse(r["watchdog_delivery_proven"])

    def test_32_bit_fadt_does_not_inherit_24_bit_rollover(self):
        self.table = fadt(flags=1 << 8)
        self.trace["fadt_sha256"] = self.params["fadt_sha256"] = digest(self.table)
        self.params["table"] = self.table
        with self.assertRaisesRegex(ValueError, "plausible"):
            self.result()
        for i, sample in enumerate(self.trace["samples"]):
            sample["counter"] = 16_000_000 + i * 3_579_545
        self.assertEqual(self.result()["wrap_crossings"], 0)

    def test_gap_that_might_hide_a_full_wrap_is_refused(self):
        with self.assertRaisesRegex(ValueError, "full counter wrap"):
            self.result(max_gap_ns=4_687_000_000)

    def test_measured_gap_above_policy_is_refused(self):
        with self.assertRaisesRegex(ValueError, "late"):
            self.result(max_gap_ns=1_000_000_999)

    def test_brackets_must_be_narrow_and_disjoint(self):
        with self.assertRaisesRegex(ValueError, "bracket"):
            self.result(max_bracket_ns=999)
        self.trace["samples"][1].update(before_ns=1000, after_ns=1500)
        with self.assertRaisesRegex(ValueError, "overlapping"):
            self.result()

    def test_frozen_and_backward_reads_are_refused(self):
        for counter in (16_000_000, 15_999_999):
            with self.subTest(counter=counter), self.assertRaisesRegex(ValueError, "progress"):
                self.trace["samples"][1]["counter"] = counter
                self.result()

    def test_counter_boolean_or_overflow_is_refused(self):
        for counter in (True, 1 << 24):
            with self.subTest(counter=counter), self.assertRaisesRegex(ValueError, "counter"):
                self.trace["samples"][0]["counter"] = counter
                self.result()

    def test_missing_or_reordered_index_refuses(self):
        self.trace["samples"][1]["seq"] = 2
        with self.assertRaisesRegex(ValueError, "reordered"):
            self.result()

    def test_wrong_reference_boot_or_trace_digest_refuses(self):
        for override in ({"boot": "cd" * 16}, {"reference": "ac" * 32}, {"trace_sha256": "ee" * 32}):
            with self.subTest(override=override), self.assertRaises(ValueError):
                self.result(**override)

    def test_duplicate_json_fields_and_unpinned_fadt_refuse(self):
        raw = json.dumps(self.trace).encode().replace(b'"samples":', b'"samples": [], "samples":', 1)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.result(raw)
        with self.assertRaisesRegex(ValueError, "FADT digest"):
            self.result(fadt_sha256="ef" * 32)
