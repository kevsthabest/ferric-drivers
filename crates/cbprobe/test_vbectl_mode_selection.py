"""Run the actual VBECTL COM entry against synthetic DOS/VBE calls.

The existing separate FreeDOS/QEMU test covers the real BIOS, DPMI and
framebuffer. Here fake mode lists exercise refusal and odd firmware metadata.
"""
import argparse
import struct
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_HOOK_INTR, UC_MODE_16
from unicorn.x86_const import (
    UC_X86_REG_AX, UC_X86_REG_CX, UC_X86_REG_DI, UC_X86_REG_DS,
    UC_X86_REG_DX, UC_X86_REG_ES, UC_X86_REG_EFLAGS,
)

RGB555 = bytes((5, 10, 5, 5, 5, 0, 1, 15))
RGB565 = bytes((5, 11, 6, 5, 5, 0, 0, 0))
BGR565 = bytes((5, 0, 6, 5, 5, 11, 0, 0))
MODE_LIST = 0xE0000


def mode(banked, linear=RGB565, *, attrs=0x0091, model=6, pitch=1600, lin_pitch=1600):
    row = bytearray(256)
    struct.pack_into("<HBxHHH", row, 0, attrs, 7, 64, 64, 0xA000)
    struct.pack_into("<HHH", row, 16, pitch, 800, 600)
    row[25] = 16  # True for both reported RGB555 and RGB565.
    row[27] = model
    row[31:39] = banked
    struct.pack_into("<I", row, 40, 0xE0000000)
    struct.pack_into("<H", row, 50, lin_pitch)
    row[54:62] = linear
    return bytes(row)


def run(binary, version, modes, tail, expected_queries, expected_exit):
    vm = Uc(UC_ARCH_X86, UC_MODE_16)
    vm.mem_map(0, 0x100000)
    vm.mem_write(0x100, binary)
    vm.mem_write(0x80, bytes((len(tail),)) + tail + b"\r")
    vm.mem_write(MODE_LIST, struct.pack("<" + "H" * (len(modes) + 1), *modes, 0xFFFF))
    queried, exits = [], []

    def address(seg, off):
        return (vm.reg_read(seg) << 4) + vm.reg_read(off)

    def interrupt(_, number, _data):
        ax = vm.reg_read(UC_X86_REG_AX)
        if number == 0x10:
            ptr = address(UC_X86_REG_ES, UC_X86_REG_DI)
            if ax == 0x4F00:
                vm.mem_write(ptr, b"VESA" + struct.pack("<H", version))
                vm.mem_write(ptr + 14, struct.pack("<HH", 0, MODE_LIST >> 4))
            elif ax == 0x4F01:
                index = vm.reg_read(UC_X86_REG_CX)
                queried.append(index)
                vm.mem_write(ptr, modes[index])
            else:
                raise AssertionError(f"unexpected BIOS mutation: AX={ax:04X}")
            vm.reg_write(UC_X86_REG_AX, 0x004F)
        elif number == 0x21 and ax >> 8 == 9:
            ptr = address(UC_X86_REG_DS, UC_X86_REG_DX)
            assert b"$" in vm.mem_read(ptr, 256), "invalid DOS string"
        elif number == 0x21 and ax >> 8 == 0x4A:
            # After a valid linear mode is found, decline the memory shrink.
            # This yields normal DOS exit 3 without requiring a fake DPMI host.
            vm.reg_write(UC_X86_REG_EFLAGS, vm.reg_read(UC_X86_REG_EFLAGS) | 1)
        elif number == 0x21 and ax >> 8 == 0x4C:
            exits.append(ax & 0xFF)
            vm.emu_stop()
        else:
            raise AssertionError(f"unexpected interrupt {number:02X}, AX={ax:04X}")

    vm.hook_add(UC_HOOK_INTR, interrupt)
    vm.emu_start(0x100, 0x10000, count=50000)
    assert queried == expected_queries, queried
    assert exits == [expected_exit], exits


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("program", type=Path)
    binary = args.parse_args().program.read_bytes()
    modes = {
        0x113: mode(RGB555),
        0x114: mode(RGB565, model=4),
        0x120: mode(BGR565),
        0x121: mode(RGB565),
    }
    run(binary, 0x0200, modes, b"800 /S /Q", list(modes), 3)
    run(binary, 0x0200, {0x113: mode(RGB555)}, b"800 /S /Q", [0x113], 2)
    run(binary, 0x0200, {0x114: mode(RGB565, attrs=0x00D1)}, b"800 /S /B /Q", [0x114], 2)
    modes = {0x120: mode(RGB565, RGB555), 0x121: mode(RGB555, RGB565, pitch=0)}
    run(binary, 0x0300, modes, b"800 /S /Q", list(modes), 3)
    run(binary, 0x0300, {0x121: modes[0x121]}, b"800 /S /B /Q", [0x121], 2)
    print("VBECTL synthetic VBE metadata: 5 cases passed")


if __name__ == "__main__":
    main()
