import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from scripts.check_gate_d_mmio import ADDRESS_MASK, PAGE, Refusal, audit


def hex64(value):
    return f"0x{value:016x}"


def pair(start, size, kind):
    return {"base": hex64(start | kind), "mask": hex64(
        (ADDRESS_MASK & ~(size - 1)) | 0x800)}


def sample():
    # Historic PTE values; every other field is synthetic for host testing.
    return {
        "schema": 1,
        "cpu_vendor": "GenuineIntel",
        "cpu_signature": "0x000006b1",
        "cpuid_edx": "0x00031020",
        "vmm_version": "0x00570005",
        "cr0": "0x80000001",
        "cr4": "0x00000000",
        "pat": "0x0007040600070406",  # PAT[2]=UC-
        "mtrrcap": "0x0000000000000501",
        "mtrr_def_type": "0x0000000000000806",
        "variable_mtrrs": [{"base": hex64(0), "mask": hex64(0)}],
        "mappings": {
            "resident": {"pte": "0xf7d04417", "pde": "0x00200007"},
            "single_page": {"pte": "0xf7d04617", "pde": "0x00201007"},
        },
    }


class GateDCacheEvidence(unittest.TestCase):
    def test_default_wb_and_pat_uc_minus_are_effective_uc(self):
        report = audit(sample())
        self.assertEqual(report["mtrr_type"], "WB")
        for v in report["mappings"].values():
            self.assertEqual(v, {"pat_index": 2, "pat_type": "UC-", "effective_type": "UC"})

    def test_pat_selection_uses_pcd_and_pwt(self):
        data = sample()
        data["mappings"]["resident"]["pte"] = "0xf7d0441f"
        self.assertEqual(audit(data)["mappings"]["resident"]["pat_index"], 3)

    def test_upper_pat_entries_are_out_of_scope(self):
        data = sample()
        data["mappings"]["resident"]["pte"] = "0xf7d0449f"
        with self.assertRaisesRegex(Refusal, "upper PAT entries"):
            audit(data)

    def test_pcd_does_not_make_a_wc_window_safe(self):
        data = sample()
        data["variable_mtrrs"] = [pair(0xF7D00000, 0x10000, 1)]
        with self.assertRaisesRegex(Refusal, "MTRR=WC, PAT=UC-"):
            audit(data)

    def test_pat_wc_refused_under_uc_and_wb_mtrrs(self):
        for kind, name in [(0, "UC"), (6, "WB")]:
            with self.subTest(mtrr=name):
                data = sample()
                data["pat"] = "0x0007040600010406"  # PAT[2]=WC
                data["mtrr_def_type"] = hex64(0x800 | kind)
                with self.assertRaisesRegex(Refusal, f"MTRR={name}, PAT=WC$"):
                    audit(data)

    def test_wc_mtrr_with_pat_uc_is_out_of_scope(self):
        data = sample()
        data["pat"] = "0x0007040600000406"  # PAT[2]=UC
        data["variable_mtrrs"] = [pair(0xF7D00000, 0x10000, 1)]
        # Intel defines effective UC here, but this decoder does not qualify it.
        with self.assertRaisesRegex(Refusal, "MTRR=WC, PAT=UC$"):
            audit(data)

    def test_pcd_does_not_override_programmed_pat(self):
        data = sample()
        data["pat"] = "0x0007040600060406"  # PAT[2]=WB
        with self.assertRaisesRegex(Refusal, "MTRR=WB, PAT=WB"):
            audit(data)

    def test_uc_range_overrides_overlapping_wb_range(self):
        data = sample()
        data["mtrrcap"] = "0x0000000000000502"
        data["variable_mtrrs"] = [pair(0xF7D00000, 0x10000, 6), pair(PAGE, 0x1000, 0)]
        self.assertEqual(audit(data)["mtrr_type"], "UC")

    def test_undefined_overlapping_ranges_are_refused(self):
        data = sample()
        data["mtrrcap"] = "0x0000000000000502"
        data["variable_mtrrs"] = [pair(0xF7D00000, 0x10000, 6), pair(PAGE, 0x1000, 1)]
        with self.assertRaisesRegex(Refusal, "undefined MTRR overlap"):
            audit(data)

    def test_noncontiguous_mask_or_unaligned_base_is_refused(self):
        for bad in [
            {"base": hex64(PAGE), "mask": hex64((ADDRESS_MASK ^ 0x2000) | 0x800)},
            pair(PAGE, 0x10000, 0),
        ]:
            with self.subTest(bad=bad):
                data = sample()
                data["variable_mtrrs"] = [bad]
                with self.assertRaisesRegex(Refusal, "noncontiguous mask or unaligned"):
                    audit(data)

    def test_incomplete_and_invalid_evidence_are_refused(self):
        for key, value in [
            ("pat", None), ("pat", "0xffffffffffffffff"),
            ("mtrr_def_type", "0x0000000000000006"),
            ("variable_mtrrs", []), ("cr0", "0xc0000001"),
            ("cr4", "0x00000020"), ("cpuid_edx", "0x00030020"),
            ("cpu_signature", "0x000006b4"), ("vmm_version", "0x00580005"),
        ]:
            with self.subTest(key=key, value=value):
                data = sample()
                data[key] = value
                with self.assertRaises(Refusal):
                    audit(data)

    def test_missing_wrong_or_large_mapping_is_refused(self):
        for key, value in [
            ("pte", "0xf7d05417"), ("pte", "0xf7d04416"),
            ("pte", "0xffffffff"), ("pde", "0x00200087"), ("pde", "0x00200006"),
        ]:
            with self.subTest(key=key, value=value):
                data = sample()
                data["mappings"]["single_page"][key] = value
                with self.assertRaisesRegex(Refusal, "not a present 4-KiB mapping"):
                    audit(data)
        data = sample()
        del data["mappings"]["resident"]
        with self.assertRaises(Refusal):
            audit(data)

    def test_historical_pte_only_is_not_evidence(self):
        with self.assertRaises(Refusal):
            audit({"mappings": sample()["mappings"]})

    def test_cli_reports_saved_evidence_only_and_refuses_duplicate_fields(self):
        script = Path(__file__).with_name("check_gate_d_mmio.py")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "capture.json"
            payload = json.dumps(sample())
            for raw, expected_code, verdict in [
                (payload, 0, "cache-evidence-only"),
                (payload.replace('"schema": 1', '"schema": 0, "schema": 1'), 1, "refused"),
            ]:
                path.write_text(raw, encoding="utf-8")
                proc = subprocess.run([sys.executable, script, path], capture_output=True, text=True)
                self.assertEqual(proc.returncode, expected_code, proc.stderr)
                self.assertEqual(json.loads(proc.stdout)["verdict"], verdict)


if __name__ == "__main__":
    unittest.main()
