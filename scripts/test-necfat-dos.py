#!/usr/bin/env python3
"""Run the real NECFAT request entry points with a scripted read-only provider."""
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
from unicorn import UC_ARCH_X86, UC_HOOK_CODE, UC_HOOK_INTR, UC_MODE_16, Uc
from unicorn import x86_const as x

SEG, REQ_SEG, BUF_SEG = 0x2500, 0x3900, 0x5000
BASE, REQ = SEG << 4, REQ_SEG << 4
PROVIDER, STOP = 0xE000, 0xE001
ROOT = Path(__file__).resolve().parents[1]


def reg(name):
    return getattr(x, "UC_X86_REG_" + name)


class Device(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "NECFAT.SYS"
            subprocess.run(["nasm", "-f", "bin", "-o", out,
                "crates/ferric-usb-provider/asm/necfat.asm"], cwd=ROOT, check=True)
            cls.image = out.read_bytes()
            cls.strategy, cls.interrupt = struct.unpack_from("<HH", cls.image, 6)

    def setUp(self):
        u = self.uc = Uc(UC_ARCH_X86, UC_MODE_16)
        u.mem_map(0, 0x100000)
        u.mem_write(BASE, self.image)
        u.mem_write(BASE + PROVIDER, b"\xcb\xf4")
        u.hook_add(UC_HOOK_INTR, self.multiplex)
        u.hook_add(UC_HOOK_CODE, self.entry)
        self.offline = False
        self.cap = 0x4641
        self.fail_at = None
        self.units = (400, 70000)
        self.calls = []

    def put(self, key, val):
        self.uc.reg_write(reg(key), val)

    def get(self, key):
        return self.uc.reg_read(reg(key))

    def multiplex(self, _uc, n, _):
        self.assertEqual((n, self.get("AX"), self.get("BX")), (0x2F, 0x1684, 0xFD0C))
        self.put("ES", SEG)
        self.put("DI", PROVIDER)

    def entry(self, uc, address, _size, _):
        if address == BASE + STOP:
            uc.emu_stop()
            return
        if address != BASE + PROVIDER:
            return
        ax = self.get("AX")
        arg = (self.get("DX") << 16) | self.get("BX")
        dest = (self.get("ES") << 4) + self.get("DI")
        self.calls.append((ax, arg, dest))
        self.put("FLAGS", self.get("FLAGS") & ~1)
        if ax == 0:
            for key, val in (("AX", 1), ("BX", 0xFD0C), ("CX", self.cap), ("DX", 0x4E42)):
                self.put(key, val)
        elif ax == 0x60:
            self.assertEqual(arg, 0)
            self.put("AX", len(self.units))
        elif ax == 0x61:
            self.put("AX", int(not self.offline and arg < len(self.units)))
        elif ax == 0x62:
            data = bytearray(53)
            struct.pack_into("<H", data, 0, 512)
            if self.units[arg] < 65535:
                struct.pack_into("<H", data, 8, self.units[arg])
            else:
                struct.pack_into("<I", data, 21, self.units[arg])
            uc.mem_write(dest, bytes(data))
            self.put("AX", 1)
        elif 0x64 <= ax <= 0x67:
            self.assertLess(arg, self.units[ax - 0x64])
            if arg == self.fail_at:
                self.put("AX", 0)
            else:
                uc.mem_write(dest, struct.pack("<HI", ax, arg) * 85 + b"\0\0")
                self.put("AX", 1)
        else:
            self.fail(f"unexpected verb {ax:x}")

    def request(self, cmd, unit=0, count=1, sector=0, buffer_segment=BUF_SEG,
                buffer_offset=0, length=30, legacy=False):
        req = bytearray(30)
        req[:3] = bytes((length, unit, cmd))
        if cmd == 4:
            struct.pack_into("<HHHH", req, 14, buffer_offset, buffer_segment, count,
                             sector if legacy else 0xFFFF)
            struct.pack_into("<I", req, 26, sector)
        self.uc.mem_write(REQ, bytes(req))
        for entry in (self.strategy, self.interrupt):
            for key, val in (("CS", SEG), ("DS", 0x1000), ("SS", SEG),
                             ("SP", 0xF000), ("ES", REQ_SEG), ("BX", 0)):
                self.put(key, val)
            self.uc.mem_write(BASE + 0xF000, struct.pack("<HH", STOP, SEG))
            self.uc.emu_start(BASE + entry, BASE + 0xFFFF, count=50000)
            self.assertEqual(self.get("IP"), STOP)
            self.assertEqual(self.get("SP"), 0xF004)
        result = self.uc.mem_read(REQ, len(req))
        return struct.unpack_from("<H", result, 3)[0], result

    def test_init_two_units_and_use_distinct_legacy_and_lba_reads(self):
        status, req = self.request(0, length=0) # DEVLOAD-compatible fixed INIT packet
        self.assertEqual(status, 0x0100)
        self.assertEqual(req[13], 2)
        self.assertEqual(self.request(4, unit=0, sector=399, legacy=True)[0], 0x0100)
        self.assertEqual(self.uc.mem_read(BUF_SEG << 4, 6), struct.pack("<HI", 0x64, 399))
        self.assertEqual(self.request(4, unit=1, count=2, sector=66000,
                                      buffer_offset=0xFFF0)[0], 0x0100)
        dest = (BUF_SEG << 4) + 0xFFF0
        self.assertEqual(self.uc.mem_read(dest, 6), struct.pack("<HI", 0x65, 66000))
        self.assertEqual(self.uc.mem_read(dest + 512, 6), struct.pack("<HI", 0x65, 66001))

    def test_reject_different_provider_without_publishing_units(self):
        self.cap = 0
        status, req = self.request(0)
        self.assertEqual((status, req[13]), (0x8102, 0))
        self.assertEqual([c[0] for c in self.calls], [0])

    def test_metadata_relative_and_destination_bounds(self):
        self.request(0)
        self.calls.clear()
        self.assertEqual(self.request(4, unit=0, count=2, sector=399)[0], 0x8102)
        self.assertEqual(self.request(4, count=2, sector=0xFFFFFFFF)[0], 0x8102)
        self.assertEqual(self.request(4, count=2, buffer_segment=0x9FE0)[0], 0x8102)
        self.assertEqual(self.request(4, unit=2)[0], 0x8101)
        self.assertEqual(self.request(4, length=22)[0], 0x8103)
        self.assertEqual(self.calls, [])

    def test_media_removed_and_no_writes_or_false_complete_count(self):
        self.request(0)
        self.fail_at = 10
        status, req = self.request(4, count=2, sector=9)
        self.assertEqual(status, 0x810B)
        self.assertEqual(struct.unpack_from("<H", req, 18)[0], 1)
        self.offline = True
        self.assertEqual(self.request(1)[0], 0x8102)
        self.assertEqual(self.request(4)[0], 0x8102)
        self.calls.clear()
        for cmd in (8, 9):
            self.assertEqual(self.request(cmd)[0], 0x8100)
        self.assertEqual(self.calls, [])


if __name__ == "__main__":
    unittest.main()
