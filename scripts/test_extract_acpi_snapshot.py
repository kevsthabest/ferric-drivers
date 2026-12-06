from dataclasses import replace
from hashlib import sha256
import struct
import unittest

from scripts.extract_acpi_snapshot import RangePin, extract
from scripts.test_check_acpi_timer_chain import APIC, FADT, ROOT, bundle, sdt
from scripts.test_check_watchdog_fadt import fadt

BOOT = "12" * 16
END = ROOT + 4096


class SnapshotExtractionTests(unittest.TestCase):
    def setup_input(self, *, xsdt=False):
        self.bundle = bundle(xsdt=xsdt)
        self.raw = bytearray(4096)
        self.put(ROOT, self.bundle["root"].data)
        self.put(FADT, self.bundle["fadt"].data)
        self.put(APIC, sdt(b"APIC"))

    def put(self, address, raw):
        offset = address - ROOT
        self.raw[offset:offset + len(raw)] = raw

    def segments(self, boundaries):
        spans = list(zip(boundaries, boundaries[1:]))
        data = tuple(bytes(self.raw[a-ROOT:b-ROOT]) for a, b in spans)
        pins = tuple(RangePin(a, b, BOOT, sha256(d).hexdigest())
                     for (a, b), d in zip(spans, data))
        return dict(pins=pins, saved_ranges=data)

    def check(self, **extra):
        return extract(**(dict(rsdp=self.bundle["rsdp"], rsdp_sha256=self.bundle["rsdp_sha256"],
                              rsdp_boot=BOOT, boot=BOOT) | self.segments([ROOT, END]) | extra))

    def test_extracts_exact_order_and_candidate_from_both_root_formats(self):
        for xsdt in (False, True):
            with self.subTest(xsdt=xsdt):
                self.setup_input(xsdt=xsdt)
                found = self.check(**self.segments([ROOT, FADT, APIC, END]))
                for key in ("root", "fadt"):
                    self.assertEqual(found[key], self.bundle[key])
                self.assertEqual(found["headers"], tuple(self.bundle["headers"]))
                self.assertFalse(found["timer_candidate"]["hardware_qualified"])
                self.assertFalse(found["live_capture_performed"])

    def test_short_revision_two_fadt_can_be_extracted_end_to_end(self):
        self.setup_input()
        self.put(FADT, fadt(rev=2, length=132))
        result = self.check()
        self.assertEqual(len(result["fadt"].data), 132)
        self.assertEqual(result["timer_candidate"]["address_source"], "legacy")
        self.assertFalse(result["timer_candidate"]["hardware_qualified"])

    def test_snapshot_hash_is_not_self_issued(self):
        self.setup_input()
        p = self.segments([ROOT, END])
        self.raw[-1] ^= 1
        p["saved_ranges"] = (bytes(self.raw),)
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            self.check(**p)

    def test_rsd_pointer_and_source_ranges_must_match_boot(self):
        self.setup_input()
        with self.assertRaisesRegex(ValueError, "same boot"):
            self.check(rsdp_boot="34" * 16)
        p = self.segments([ROOT, END])
        with self.assertRaisesRegex(ValueError, "different-boot"):
            self.check(**(p | {"pins": (replace(p["pins"][0], boot="34" * 16),)}))

    def test_crossed_range_even_if_adjacent_is_refused(self):
        self.setup_input()
        for edge in (ROOT + 12, FADT + 70, APIC + 12):
            with self.subTest(edge=edge), self.assertRaisesRegex(ValueError, "crosses"):
                self.check(**self.segments([ROOT, edge, END]))

    def test_range_overlaps_and_incomplete_bytes_refuse(self):
        self.setup_input()
        p = self.segments([ROOT, FADT, END])
        with self.assertRaisesRegex(ValueError, "overlapping"):
            self.check(**(p | {"pins": (p["pins"][0], replace(p["pins"][1], start=FADT-1))}))
        with self.assertRaisesRegex(ValueError, "extent"):
            self.check(**(p | {"saved_ranges": (p["saved_ranges"][0], p["saved_ranges"][1][:-1])}))

    def test_no_fallback_from_preferred_xsdt(self):
        self.setup_input(xsdt=True)
        self.put(ROOT, sdt(b"RSDT", struct.pack("<II", FADT, APIC)))
        with self.assertRaisesRegex(ValueError, "root signature"):
            self.check()

    def test_no_ambiguous_fadt_or_self_reference(self):
        self.setup_input()
        self.put(APIC, self.bundle["fadt"].data)
        with self.assertRaisesRegex(ValueError, "one linked FADT"):
            self.check()
        self.put(ROOT, sdt(b"RSDT", struct.pack("<I", ROOT)))
        with self.assertRaisesRegex(ValueError, "self-referencing"):
            self.check()

    def test_root_checksum_is_checked_before_reading_children(self):
        self.setup_input()
        self.put(ROOT, sdt(b"RSDT", struct.pack("<I", 0xDEAD0000)))
        self.raw[9] ^= 1
        with self.assertRaisesRegex(ValueError, "root checksum"):
            self.check()

    def test_refuses_unmapped_child_even_with_authentic_snapshot_bytes(self):
        self.setup_input()
        self.put(ROOT, sdt(b"RSDT", struct.pack("<II", FADT, END + 1)))
        with self.assertRaisesRegex(ValueError, "crosses"):
            self.check()
