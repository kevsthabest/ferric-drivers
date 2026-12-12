"""Exercise the packaged VBEMODE.COM through mocked BIOS and DOS calls."""
import struct
import sys
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_HOOK_INTR, UC_MODE_16
from unicorn.x86_const import (
    UC_X86_REG_AX, UC_X86_REG_BX, UC_X86_REG_CX, UC_X86_REG_DI,
    UC_X86_REG_DS, UC_X86_REG_DX, UC_X86_REG_ES,
)

from test_vbectl_mode_selection import RGB555, RGB565, mode


def exercise(binary, tail, rows, *, fail_set=False, wrong_readback=False,
             restore_fails=False, initial=3, terminated=True):
    vm = Uc(UC_ARCH_X86, UC_MODE_16)
    vm.mem_map(0, 0x100000)
    vm.mem_write(0x100, binary)
    vm.mem_write(0x80, bytes((len(tail),)) + tail + b"\r")
    values = tuple(rows) + ((0xFFFF,) if terminated else (0,) * 513)
    vm.mem_write(0xEFFF0, struct.pack(f"<{len(values)}H", *values))
    mutations, exits, output = [], [], bytearray()
    state = initial
    requested = None

    def addr(seg, offset):
        return (vm.reg_read(seg) << 4) + vm.reg_read(offset)

    def interrupt(_, number, _data):
        nonlocal state, requested
        ax = vm.reg_read(UC_X86_REG_AX)
        bx = vm.reg_read(UC_X86_REG_BX)
        buf = addr(UC_X86_REG_ES, UC_X86_REG_DI)
        if number == 0x10:
            if ax == 0x4F00:
                vm.mem_write(buf, b"VESA\x00\x03")
                vm.mem_write(buf + 14, struct.pack("<HH", 0xFFF0, 0xE000))
            elif ax == 0x4F01:
                vm.mem_write(buf, rows[vm.reg_read(UC_X86_REG_CX)])
            elif ax == 0x4F02:
                mutations.append(bx)
                requested, state = bx, 0x7F
                if fail_set:
                    vm.reg_write(UC_X86_REG_AX, 0x014F)
                    return
            elif ax == 0x4F03:
                vm.reg_write(UC_X86_REG_BX, requested ^ int(wrong_readback))
            elif ax >> 8 == 0x0F:
                vm.reg_write(UC_X86_REG_AX, 0x5000 | state)
                return
            elif ax == 3:
                mutations.append(3)
                if not restore_fails:
                    state = 3
                return
            else:
                raise AssertionError(f"unexpected video verb {ax:04x}")
            vm.reg_write(UC_X86_REG_AX, 0x004F)
        elif number == 0x21 and ax >> 8 == 9:
            s = vm.mem_read(addr(UC_X86_REG_DS, UC_X86_REG_DX), 150)
            assert b"$" in s
            output.extend(s.split(b"$", 1)[0])
        elif number == 0x21 and ax >> 8 == 2:
            output.append(vm.reg_read(UC_X86_REG_DX) & 0xFF)
        elif number == 0x21 and ax >> 8 == 0x4C:
            exits.append(ax & 0xFF)
            vm.emu_stop()
        else:
            raise AssertionError(f"unexpected interrupt {number:02x}, {ax:04x}")

    vm.hook_add(UC_HOOK_INTR, interrupt)
    vm.emu_start(0x100, 0x10000, count=200000)
    assert len(exits) == 1
    return exits[0], mutations, output.decode("ascii")


def main():
    binary = Path(sys.argv[1]).read_bytes()
    rows = {}
    for i, bpp in enumerate((4, 8, 15, 16, 24, 32)):
        row = bytearray(mode(RGB555, RGB565, model=6 if bpp >= 15 else 4,
                             attrs=0xD1 if bpp == 32 else 0x91))
        row[25] = bpp
        struct.pack_into("<HH", row, 18, 800 if bpp != 4 else 320, 600 if bpp != 4 else 200)
        rows[0x11A + i] = bytes(row)
    # Use more than the old inventory cap, with an exact mode at the end.
    rows = {**{i: bytes(256) for i in range(1, 140)}, **rows}
    status, mutations, out = exercise(binary, b"", rows)
    assert (status, mutations) == (0, [])
    for i, bpp in enumerate((4, 8, 15, 16, 24, 32)):
        wh = "320x200" if bpp == 4 else "800x600"
        assert f"{0x11A+i:04X} {wh}x{bpp} bpp" in out, out
    assert "011D 800x600x16 bpp BANK=5/5/5 LFB=5/6/5" in out
    assert "011F 800x600x32 bpp LFB=5/6/5" in out
    assert exercise(binary, b" 011d l ", rows)[:2] == (0, [0x411D, 3])
    assert exercise(binary, b"011D B", rows)[:2] == (0, [0x011D, 3])
    assert exercise(binary, b"011F B", rows)[:2] == (3, [])
    assert exercise(binary, b"001G B", rows)[:2] == (2, [])
    assert exercise(binary, b"011D LX", rows)[:2] == (2, [])
    assert exercise(binary, b"011D L", rows, initial=7)[:2] == (3, [])
    assert exercise(binary, b"011D L", rows, fail_set=True)[:2] == (4, [0x411D, 3])
    assert exercise(binary, b"011D L", rows, wrong_readback=True)[:2] == (4, [0x411D, 3])
    assert exercise(binary, b"011D L", rows, restore_fails=True)[:2] == (5, [0x411D, 3])
    assert exercise(binary, b"", rows, terminated=False)[:2] == (1, [])
    print("VBEMODE: 11 catalog, exact-selection, refusal and restore cases passed")


if __name__ == "__main__":
    main()
