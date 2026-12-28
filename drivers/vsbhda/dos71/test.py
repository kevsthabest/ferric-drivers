"""Run real D71CHECK.COM instructions with mocked DOS and XMS services."""
from pathlib import Path
from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR
from unicorn.x86_const import *
code = Path('D71CHECK.COM').read_bytes()

def run(case, expected):
    u = Uc(UC_ARCH_X86, UC_MODE_16)
    u.mem_map(0, 0x100000)
    u.mem_write(0x10100, code)
    u.mem_write(0x20000, bytes.fromhex('cd fe cb'))
    for reg in (UC_X86_REG_CS, UC_X86_REG_DS, UC_X86_REG_SS):
        u.reg_write(reg, 0x1000)
    u.reg_write(UC_X86_REG_SP, 0xfffe)
    result = []
    def interrupt(cpu, n, _):
        ax = cpu.reg_read(UC_X86_REG_AX)
        put = cpu.reg_write
        if n == 0x2f:
            if ax == 0x1600: put(UC_X86_REG_AL, 4 if case=='win' else 0)
            elif ax == 0x160a:
                if case=='enhanced': put(UC_X86_REG_AX, 0)
            elif ax == 0x1687:
                if case=='dpmi': put(UC_X86_REG_AX, 0)
            elif ax == 0x4300: put(UC_X86_REG_AL, 0 if case=='missing' else 128)
            elif ax == 0x4310:
                put(UC_X86_REG_ES, 0x2000)
                put(UC_X86_REG_BX, 0)
            else: raise AssertionError(ax)
        elif n == 0xfe and ax >> 8 == 0:
            put(UC_X86_REG_AX, 0x200 if case=='old' else 0x300)
        elif n == 0xfe and ax >> 8 == 0x88:
            put(UC_X86_REG_EAX, 32771 if case=='fragmented' else 32772)
            put(UC_X86_REG_EDX, 98303 if case=='low' else 98304)
            put(UC_X86_REG_BL, 128 if case=='error' else 0)
        elif n == 0x21 and ax == 0x3306:
            put(UC_X86_REG_BX, 0x0007 if case=='wrong' else 0xa07)
        elif n == 0x21 and ax >> 8 == 9: pass
        elif n == 0x21 and ax >> 8 == 0x4c:
            result.append(ax & 255)
            cpu.emu_stop()
        else: raise AssertionError((n,ax))
    u.hook_add(UC_HOOK_INTR, interrupt)
    u.emu_start(0x10100,0x1ffff,count=150)
    assert result == [expected], (case,result)
for key,value in dict(ok=0,win=2,enhanced=2,wrong=3,dpmi=4,missing=5,
                      fragmented=5,low=5,old=5,error=5).items():
    run(key,value)
print('DOS 7.10 guard: 10 scenarios passed')
