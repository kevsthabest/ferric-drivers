"""Run only the assembled 16-bit COM with synthetic DOS and ALi mixer ports."""
from pathlib import Path
import struct
import sys
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR, UC_HOOK_INSN, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE
from unicorn.x86_const import (
    UC_X86_REG_AX as AX, UC_X86_REG_BX as BX, UC_X86_REG_CS as CS,
    UC_X86_REG_DS as DS, UC_X86_REG_ES as ES, UC_X86_REG_DX as DX,
    UC_X86_REG_SS as SS, UC_X86_REG_EFLAGS as FLAGS,
    UC_X86_INS_IN, UC_X86_INS_OUT,
)

COM = Path(sys.argv.pop(1)).read_bytes()


def exercise(tail, *, vectors=None, seq=None, signature=b'FA\x01', tick=1,
             size=512, strategy=0, resize=True, alloc_error=8):
    vm = Uc(UC_ARCH_X86, UC_MODE_16)
    vm.mem_map(0, 0x100000)
    get, put = vm.reg_read, vm.reg_write
    for reg in (CS, DS, ES, SS):
        put(reg, 0x1000)
    vm.mem_write(0x10100, COM)
    vm.mem_write(0x10080, bytes([len(tail)]) + tail + b'\r')
    vm.mem_write(0x46c, struct.pack('<H', 65534))
    calls, exits, output, ports = [], [], bytearray(), []
    count = 0

    def carry(value):
        put(FLAGS, (get(FLAGS) & ~1) | int(value))

    def dos(u, num, _):
        assert num == 0x21, num
        ax = get(AX)
        calls.append(ax)
        if ax >> 8 == 0x4a:
            assert get(ES) == 0x1000 and get(BX)*16 >= len(COM)+256
            carry(not resize)
        elif ax in (0x3560, 0x35f1):
            segment, offset, byte = (vectors or {}).get(ax & 255, (0, 0, 0))
            put(ES, segment)
            put(BX, offset)
            addr = segment*16+offset
            if 0x500 <= addr < 0x100000:
                u.mem_write(addr, byte if isinstance(byte, bytes) else bytes([byte]))
        elif ax == 0x5800:
            put(AX, strategy)
            carry(False)
        elif ax >> 8 == 0x48:
            assert get(BX) == 0xffff
            put(BX, size*64+31)
            put(AX, alloc_error)
            carry(True)
        elif ax >> 8 == 9:
            start = get(DS)*16+get(DX)
            output.extend(bytes(u.mem_read(start, 512)).split(b'$', 1)[0])
            put(AX, 0x0924)
        elif ax >> 8 == 0x4c:
            exits.append(ax & 255)
            u.emu_stop()
        else:
            raise AssertionError(hex(ax))

    def select(u, port, width, value, _):
        assert port == 0x224 and width == 1
        assert value in range(0xe0,0xea) or value == 0x22
        ports.append(value)

    def read(u, port, width, _):
        nonlocal count
        assert port == 0x225 and width == 1 and seq is not None
        if ports[-1] == 0xe0:
            count += 1
            u.mem_write(0x46c, struct.pack('<H', (65534+count*tick) & 65535))
        snap = signature + bytes(3) + struct.pack('<I', seq[min(count,len(seq))-1])
        return snap[ports[-1]-0xe0]

    # Reject even a speculative read of the supplied F1h target.
    def touched(u, access, addr, size, value, user_data):
        raise AssertionError(f'F1h target accessed at {addr:x}')

    if vectors and 0xf1 in vectors:
        seg, off, data = vectors[0xf1]
        start = seg*16 + off
        end = start + (len(data) if isinstance(data, bytes) else 1) - 1
        vm.hook_add(UC_HOOK_MEM_READ | UC_HOOK_MEM_WRITE, touched, None, start, end)
    vm.hook_add(UC_HOOK_INTR, dos)
    vm.hook_add(UC_HOOK_INSN, select, None, 1, 0, UC_X86_INS_OUT)
    vm.hook_add(UC_HOOK_INSN, read, None, 1, 0, UC_X86_INS_IN)
    vm.emu_start(0x10100, 0xfffff, count=12000000)
    assert len(exits) == 1, (tail, calls)
    if ports:
        assert ports[-1] == 0x22
    return exits[0], bytes(output)


class Checks(unittest.TestCase):
    def test_vectors(self):
        self.assertEqual(exercise(b' /V')[0], 0)
        for seg, off, byte, want in [
            (0xf000,0x100,0xcf,0), (0x2000,0,0xcf,0),
            (0x2000,0,0xeb,2), (0x3000,0,0x00,2),
            (0x0000,1,0xcf,2), (0xffff,0xffff,0xcf,2),
            (0xb800,0,0xcf,2), (0xe000,0,0xcf,2)
        ]:
            rc, output = exercise(b' /v', vectors={0x60: (seg,off,byte)})
            self.assertEqual(rc, want)
            if want:
                self.assertIn(b'60h busy', output)

    def test_f1_report_only(self):
        # Both owner dumps start here at 6E64, four bytes into the DEBUG row.
        agent = bytes.fromhex('0A FD 7A 04 40 FF 64 FB A0 02 A4 F5 F0 FB')
        boot = bytes.fromhex('07 80 E9 08 F6 D9 B8 20 0E CD 10 E2 F9 5A 59 EB E0 BF')
        for seg, off, data in [
            (0xc0, 0x6e64, agent), (0xc0, 0x6e64, boot),
            (0xc1, 0x6e54, boot), (0, 0, 0), (0xffff, 0xffff, 0),
            (0xb800, 0, 0xeb), (0xf000, 0xabcd, 0xcf), (0x2000, 0x12, 0x90)
        ]:
            with self.subTest(seg=seg, off=off, data=data):
                rc, out = exercise(b' /V', vectors={0xf1: (seg, off, data)})
                self.assertEqual(rc, 0)
                self.assertIn(f'INT F1h = {seg:04X}:{off:04X} (report only)'.encode(), out)
        for data in [agent, boot]:
            rc, out = exercise(b' /V', vectors={
                0x60: (0x2000, 0, 0xeb), 0xf1: (0xc0, 0x6e64, data)})
            self.assertEqual(rc, 2)
            self.assertIn(b'60h busy', out)

    def test_audio(self):
        for seq, want in [([1,1,2,3],0), ([0xffffffff,0,1],0), ([9,0],4),
                          ([0],4), ([8,9],4), ([5,7],0)]:
            self.assertEqual(exercise(b' /A',seq=seq)[0], want)
        self.assertEqual(exercise(b' /A',seq=[0],signature=b'FA\x02')[0],3)
        self.assertEqual(exercise(b' /A',seq=[0],tick=0)[0],4)

    def test_memory(self):
        for size in (0, 1, 255, 511, 512, 640):
            rc, out = exercise(b' /M 512',size=size)
            self.assertEqual(rc, 5 if size < 512 else 0)
            self.assertIn(f'{size:03d} KiB'.encode(),out)
        self.assertEqual(exercise(b' /M')[0],0)
        self.assertEqual(exercise(b' /m 512  ')[0],0)
        for kw in [dict(strategy=0x80),dict(resize=False),dict(alloc_error=7)]:
            self.assertEqual(exercise(b' /M',**kw)[0],6)

    def test_usage(self):
        for tail in [b'', b' /A 1', b' /M -1', b' /M 641', b' /V x', b' /M2',
                     b' /M 512x', b' /M 4 5', b' '*127]:
            self.assertEqual(exercise(tail)[0],1)


if __name__ == '__main__':
    unittest.main()
