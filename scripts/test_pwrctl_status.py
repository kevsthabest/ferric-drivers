"""Exercise the actual PWRCTL COM with mocked DOS and FD05/FD01 calls."""
import sys
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR, UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_AX as AX, UC_X86_REG_BX as BX,
    UC_X86_REG_CS as CS, UC_X86_REG_DS as DS, UC_X86_REG_ES as ES,
    UC_X86_REG_SS as SS, UC_X86_REG_SP as SP, UC_X86_REG_DI as DI,
    UC_X86_REG_EFLAGS as FLAGS)


def run(command, device, reply, carry, expected_verb, level=None):
    u = Uc(UC_ARCH_X86, UC_MODE_16)
    u.mem_map(0, 0x100000)
    for reg in (CS, DS, ES, SS):
        u.reg_write(reg, 0x1000)
    u.reg_write(SP, 0xfffe)
    u.mem_write(0x10100, Path(sys.argv[1]).read_bytes())
    u.mem_write(0x10080, bytes([len(command)]) + command + b'\r')
    u.mem_write(0x30000, b'\xcb')  # retf
    exits, calls = [], []

    def interrupt(u, num, _):
        ax = u.reg_read(AX)
        if num == 0x2f and ax == 0x1684:
            u.reg_write(ES, 0x3000 if u.reg_read(BX) == device else 0)
            u.reg_write(DI, 0)
        elif num == 0x21 and ax >> 8 == 0x4c:
            exits.append(ax & 255)
            u.emu_stop()
        elif num == 0x21 and ax >> 8 in (2, 9):
            u.reg_write(FLAGS, u.reg_read(FLAGS) ^ 1)
        else:
            raise AssertionError((num, ax))

    def provider(u, address, size, _):
        calls.append(u.reg_read(AX))
        if level is not None:
            assert u.reg_read(BX) == level
        if command.endswith(b' 1'):
            assert u.reg_read(BX) == 1
        if reply is not None:
            if reply:
                u.mem_write(u.reg_read(ES)*16 + u.reg_read(DI), reply[:1024])
            u.reg_write(AX, len(reply))
        u.reg_write(FLAGS, (u.reg_read(FLAGS) & ~1) | carry)

    u.hook_add(UC_HOOK_INTR, interrupt)
    u.hook_add(UC_HOOK_CODE, provider, begin=0x30000, end=0x30000)
    u.emu_start(0x10100, 0xfffff, count=100000)
    assert calls == ([expected_verb] if expected_verb is not None else []), calls
    assert len(exits) == 1, exits
    return exits[0]


for cmd, verb in [(b' BATTERY', 0x3c), (b' THROTTLE 1', 0x3d), (b' THROTTLE 0', 0x3d)]:
    for data, cf, rc in [(b'OK',0,0), (b'refused',1,1), (None,1,1),
                         (b'',0,1), (b'x'*1025,0,1)]:
        assert run(cmd, 0xfd05, data, cf, verb) == rc
    assert run(cmd, 0xfd01, b'legacy', 0, verb-3) == 0
    assert run(cmd, 0, b'', 0, None) == 1
for tail in (b'10', b'1x', b'1 extra', b'OFF 1', b'08', b'9', b'1\t0', b'00'):
    assert run(b' THROTTLE ' + tail, 0xfd05, b'OK', 0, None) == 1
for level in range(9):
    assert run(f' THROTTLE {level}  '.encode(), 0xfd05, b'OK', 0, 0x3d, level % 8) == 0
assert run(b' THROTTLE off', 0xfd05, b'OK', 0, 0x3d, 0) == 0
assert run(b' THROTTLE', 0xfd05, b'OK', 0, 0x3c) == 0
print('40 PWRCTL exit, dispatch and argument checks passed')
