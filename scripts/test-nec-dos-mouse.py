#!/usr/bin/env python3
"""Execute the assembled NECBLK INT 33h handler against a scripted OHCI seam."""
from collections import deque
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from unicorn import UC_ARCH_X86, UC_HOOK_CODE, UC_MODE_16, Uc
from unicorn import x86_const as x86

ROOT = Path(__file__).resolve().parents[1]
SEG = 0x2500
BASE = SEG << 4
ADDR, CALLBACK, STOP = 0xE000, 0xE001, 0xE002
FLAGS = 0x202


def reg(name):
    return getattr(x86, "UC_X86_REG_" + name)


class Mouse(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as d:
            src = Path(d, "handler.asm")
            out = Path(d, "handler.com")
            src.write_text(
                '%include "crates/ferric-usb-provider/asm/usbprep.asm"\n'
                'dw int33_handler, entry\n'
            )
            switches = ('USB_EMU', 'USB_NEC_START', 'USB_NEC_MIX', 'USB_BLOCK_RO',
                        'USB_EMU_MOUSE', 'USB_EMU_INT33', 'USB_EMU_MIX', 'USB_DOS_MOUSE_V2')
            subprocess.run(["nasm", *("-D" + s + "=1" for s in switches),
                            "-f", "bin", "-o", out, src], cwd=ROOT, check=True)
            cls.image = out.read_bytes()
            cls.handler, cls.entry = struct.unpack("<HH", cls.image[-4:])

    def setUp(self):
        self.u = Uc(UC_ARCH_X86, UC_MODE_16)
        self.u.mem_map(0, 0x100000)
        self.u.mem_write(BASE + 0x100, self.image)
        self.u.mem_write(BASE + self.entry, struct.pack("<HH", ADDR, SEG))
        self.u.mem_write(BASE + ADDR, bytes([0xCB, 0xCB, 0xF4]))
        self.u.mem_write(0x449, bytes([3, 80, 0]))
        self.u.mem_write(0x484, bytes([24]))
        self.queue = deque()
        self.calls = []
        self.events = []
        self.u.hook_add(UC_HOOK_CODE, self.hook)

    def hook(self, uc, address, _size, _data):
        if address == BASE + ADDR:
            self.assertEqual(self.get("AX"), 0x1E)
            self.assertEqual(self.get("DX"), 0)
            self.calls.append(self.get("BX"))
            self.put("EAX", self.queue.popleft() if self.queue else 0)
        if address == BASE + CALLBACK:
            self.events.append(tuple(self.get(r) for r in ("AX", "BX", "CX", "DX", "SI", "DI")))
            for r in ("DS", "BX", "CX", "DX", "SI", "DI"):
                self.put(r, 0xBEEF)
        if address == BASE + STOP:
            uc.emu_stop()

    def get(self, name):
        return self.u.reg_read(reg(name))

    def put(self, name, val):
        self.u.reg_write(reg(name), val)

    def call(self, ax, bx=0, cx=0, dx=0, es=0):
        for r, n in dict(AX=ax, BX=bx, CX=cx, DX=dx, ES=es,
                         CS=SEG, DS=0x1000, SS=SEG, SP=0xF000, FLAGS=FLAGS).items():
            self.put(r, n)
        self.u.mem_write(BASE + 0xF000, struct.pack("<HHH", STOP, SEG, FLAGS))
        self.u.emu_start(BASE + self.handler, BASE + 0xFFFF, count=50000)
        self.assertEqual(self.get("IP"), STOP)
        self.assertEqual(self.get("SP"), 0xF006)
        self.assertEqual(self.get("DS"), 0x1000)
        return tuple(self.get(r) for r in ("AX", "BX", "CX", "DX"))

    def feed(self, buttons, dx=0, dy=0):
        self.queue.append(0x1000000 | (buttons << 16) | ((dy & 255) << 8) | (dx & 255))

    def test_text_geometry_reset_and_last_cell(self):
        for cols, rows in [(80, 25), (80, 50), (40, 25), (132, 43)]:
            self.u.mem_write(0x44a, struct.pack("<H", cols))
            self.u.mem_write(0x484, bytes([rows-1]))
            self.call(0)
            right = (80 if cols == 40 else cols)*8-1
            bottom = rows*8-1
            self.assertEqual(self.call(0x31), (0, 0, right, bottom))
            self.call(4, cx=right, dx=bottom)
            cell = 0xb8000 + (cols*rows-1)*2
            self.u.mem_write(cell, b'Z\x07')
            self.call(1)
            self.assertEqual(self.u.mem_read(cell, 2), b'Z\x70')
            self.call(2)
            self.assertEqual(self.u.mem_read(cell, 2), b'Z\x07')

    def test_changed_layout_never_restores_stale_text(self):
        for addr, value in [(0x449, 2), (0x44a, 40), (0x484, 49), (0x462, 1)]:
            self.u.mem_write(0x449, bytes([3, 80, 0]))
            self.u.mem_write(0x484, bytes([24]))
            self.u.mem_write(0x462, bytes([0]))
            self.call(0)
            cell = 0xb8000 + 2*(12*80+40)
            self.u.mem_write(cell, b'X\x07')
            self.call(1)
            self.u.mem_write(addr, bytes([value]))
            self.call(2)
            self.assertEqual(self.u.mem_read(cell, 2), b'X\x70')

    def test_game_bounds_and_no_graphics_overlay(self):
        self.u.mem_write(0x449, bytes([0xff]))
        for width, height in [(640,480),(800,600),(1024,768),(1280,1024)]:
            self.call(0)
            self.call(7, cx=0, dx=width-1)
            self.call(8, cx=0, dx=height-1)
            self.call(4, cx=width-2, dx=height-2)
            self.call(1)
            self.feed(1, 7, 8)
            self.assertEqual(self.call(3)[1:], (1,width-1,height-1))
            self.assertEqual(self.call(5)[2:], (width-1,height-1))
            self.feed(0)
            self.assertEqual(self.call(3)[1], 0)
            self.call(2)
        self.assertFalse(any(self.u.mem_read(0xa0000, 0x20000)))

    def test_complete_click_between_polls(self):
        self.assertEqual(self.call(0x21)[:2], (0xFFFF, 3))
        self.calls.clear()
        self.feed(1, 9, -2)
        self.feed(1, 3, 2)
        self.feed(0, -2, 1)
        self.assertEqual(self.call(3)[1:], (0, 330, 101))
        self.assertEqual(self.calls, [1, 0, 0, 0])
        self.assertEqual(self.call(5)[:4], (0, 1, 329, 98))
        self.assertEqual(self.call(6)[:4], (0, 1, 330, 101))
        self.assertEqual(self.call(5)[:2], (0, 0))
        self.assertEqual(self.call(6, bx=0x100), (0, 0, 0, 0))
        self.assertEqual(self.call(0xB)[2:], (10, 1))

    def test_each_button_delivers_masked_callbacks_and_counts(self):
        self.call(0xC, cx=0x7F, dx=CALLBACK, es=SEG)
        for button in (1, 2, 4):
            self.feed(button, 2, -1)
            self.feed(0)
        self.assertEqual(self.call(3)[1:], (0, 326, 97))
        self.assertEqual([e[0] for e in self.events], [3, 4, 9, 16, 33, 64])
        self.assertEqual(self.events[0], (3, 1, 322, 99, 2, 0xFFFF))
        for i in range(3):
            self.assertEqual(self.call(5, bx=i)[1], 1)
            self.assertEqual(self.call(6, bx=i)[1], 1)
        self.call(0x14)
        self.assertEqual(self.get("ES"), SEG)
        self.assertEqual(self.get("DX"), CALLBACK)
        self.assertEqual(self.get("CX"), 0x7F)
        self.feed(1)
        self.call(3)
        self.assertEqual(len(self.events), 6)
        self.call(0x21)
        self.assertEqual(self.call(5)[1], 0)

    def test_reset_suppresses_queued_callbacks_before_clearing_edges(self):
        for reset in (0, 0x21):
            self.call(0xC, cx=0x7F, dx=CALLBACK, es=SEG)
            self.feed(1, 1, 0)
            self.assertEqual(self.call(reset)[:2], (0xFFFF, 3))
            self.assertEqual(self.events, [])
            self.assertEqual(self.call(5)[1], 0)
            self.feed(0)
            self.call(3)
            self.assertEqual(self.events, [])

    def test_callback_can_hide_and_show_without_nested_poll(self):
        here = 0xB8000 + 2 * (80 * 12 + 40)
        self.u.mem_write(here, b'X\x07')
        self.call(1)
        stub = 0xE020
        # Simulate INT 33h with PUSHF / far CALL to the IRET handler.
        # The callback hides, then shows the cursor. Inspect VRAM before
        # outer polling can conceal a missed nested redraw.
        def api(verb):
            return b"\xb8" + struct.pack("<H", verb) + b"\x9c\x9a" + struct.pack("<HH", self.handler, SEG)
        self.u.mem_write(BASE + stub, api(2) + api(1) + b"\xcb")
        seen = []
        def see(_uc, address, _size, _data):
            if address in (BASE + stub + 9, BASE + stub + 18):
                seen.append(bytes(self.u.mem_read(here, 2)))
        self.u.hook_add(UC_HOOK_CODE, see)
        self.call(0xC, cx=2, dx=stub, es=SEG)
        self.calls.clear()
        self.feed(1)
        self.call(3)
        self.assertEqual(seen, [b'X\x07', b'X\x70'])
        self.assertEqual(self.calls, [1, 0])

    def test_text_cursor_show_hide_page_and_application_writes(self):
        here = 0xB8000 + 2 * (80 * 12 + 40)
        next_cell = here + 2
        self.u.mem_write(here, b'X\x07Y\x07')
        self.call(1)
        self.assertEqual(self.u.mem_read(here, 2), b'X\x70')
        self.call(1)
        self.call(2)
        self.assertEqual(self.u.mem_read(here, 2), b'X\x07')
        self.call(1)
        self.u.mem_write(here, b'Z\x1e')
        self.feed(0, 8)
        self.call(3)
        self.assertEqual(self.u.mem_read(here, 4), b'Z\x1eY\x70')
        self.call(2)
        self.assertEqual(self.u.mem_read(next_cell, 2), b'Y\x07')
        self.u.mem_write(0x449, bytes([0x13]))
        self.call(1)
        self.assertEqual(self.u.mem_read(next_cell, 2), b'Y\x07')


if __name__ == "__main__":
    unittest.main()
