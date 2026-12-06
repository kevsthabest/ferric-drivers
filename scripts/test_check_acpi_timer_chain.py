from dataclasses import replace
from hashlib import sha256
import struct
import unittest

from scripts.check_acpi_timer_chain import Export, validate
from scripts.test_check_rsdp_capture import capture
from scripts.test_check_watchdog_fadt import checksum, fadt

ROOT, FADT, APIC = 0x1FF000, 0x1FF400, 0x1FF800
SPANS = ((0x1FF000, 0x200000),)


def sdt(signature, entries=b""):
    data = bytearray(36 + len(entries))
    struct.pack_into("<4sIB", data, 0, signature, len(data), 1)
    data[36:] = entries
    return checksum(data)


def export(address, data):
    return Export(address, data, sha256(data).hexdigest())


def bundle(*, xsdt=False, entries=(FADT, APIC)):
    rsdp = capture(rsdt=ROOT, revision=2 if xsdt else 0, xsdt=ROOT if xsdt else 0)
    width = 8 if xsdt else 4
    root = sdt(b"XSDT" if xsdt else b"RSDT", b"".join(x.to_bytes(width, "little") for x in entries))
    raw = fadt()
    return {
        "rsdp": rsdp, "rsdp_sha256": sha256(rsdp).hexdigest(),
        "root": export(ROOT, root), "fadt": export(FADT, raw),
        "headers": [export(FADT, raw[:36]), export(APIC, sdt(b"APIC"))],
        "firmware_spans": SPANS,
    }


class AcpiChainTests(unittest.TestCase):
    def test_both_root_formats_bind_candidate_without_qualifying_hardware(self):
        for xsdt in [False, True]:
            with self.subTest(xsdt=xsdt):
                got = validate(**bundle(xsdt=xsdt))
                self.assertEqual(got["system_io_base"], 0x480)
                self.assertIs(got["hardware_qualified"], False)

    def test_mismatched_root_address_and_table_kind_refuse(self):
        v = bundle()
        with self.assertRaisesRegex(ValueError, "differs"):
            validate(**(v | {"root": replace(v["root"], physical=ROOT + 4)}))
        wrong = export(ROOT, sdt(b"XSDT", struct.pack("<Q", FADT)))
        with self.assertRaisesRegex(ValueError, "signature"):
            validate(**(v | {"root": wrong}))

    def test_missing_reordered_or_wrong_address_headers_refuse(self):
        v = bundle()
        for headers in (v["headers"][:1], v["headers"][::-1],
                        [replace(v["headers"][0], physical=FADT+4), v["headers"][1]]):
            with self.subTest(headers=headers), self.assertRaisesRegex(ValueError, "header index"):
                validate(**(v | {"headers": headers}))

    def test_ambiguous_duplicate_and_missing_fadt_refuse(self):
        v = bundle()
        for apic in [export(APIC, fadt()[:36]), export(APIC, sdt(b"SSDT"))]:
            # Demonstrate two FADTs in one case, zero in the other.
            first = v["headers"][0] if apic.data[:4] == b"FACP" else export(FADT, sdt(b"APIC"))
            with self.assertRaisesRegex(ValueError, "one linked FADT"):
                validate(**(v | {"headers": [first, apic]}))
        for entries in [(FADT, FADT), (FADT, ROOT), (FADT, 0)]:
            with self.subTest(entries=entries), self.assertRaisesRegex(ValueError, "invalid ACPI root entry"):
                validate(**bundle(entries=entries))

    def test_changed_or_unlinked_full_fadt_is_refused(self):
        v = bundle()
        with self.assertRaisesRegex(ValueError, "one linked"):
            validate(**(v | {"fadt": replace(v["fadt"], physical=FADT + 4)}))
        with self.assertRaisesRegex(ValueError, "header changed"):
            validate(**(v | {"fadt": export(FADT, fadt(legacy=0x484))}))

    def test_unknown_firmware_span_or_truncated_boundaries_refuse(self):
        v = bundle()
        for spans in [(), ((ROOT, FADT + 35),), ((ROOT, FADT + 115), (APIC, 0x200000))]:
            with self.subTest(spans=spans), self.assertRaisesRegex(ValueError, "range"):
                validate(**(v | {"firmware_spans": spans}))
        wrong = bundle(entries=(FADT, FADT + 36))
        wrong["headers"][1] = export(FADT + 36, sdt(b"APIC"))
        with self.assertRaisesRegex(ValueError, "overlapping"):
            validate(**wrong)

    def test_hash_and_checksum_are_distinct_requirements(self):
        v = bundle()
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            validate(**(v | {"root": replace(v["root"], sha256="a" * 64)}))
        bad = bytearray(v["root"].data)
        bad[9] ^= 1
        with self.assertRaisesRegex(ValueError, "checksum"):
            validate(**(v | {"root": export(ROOT, bytes(bad))}))
