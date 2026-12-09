"""Mock the DOS/Jemm boundary of the real assembled passive client."""
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR
from unicorn.x86_const import (UC_X86_REG_AX, UC_X86_REG_BX, UC_X86_REG_CS,
                              UC_X86_REG_DI, UC_X86_REG_DS, UC_X86_REG_DX,
                              UC_X86_REG_EFLAGS, UC_X86_REG_ES, UC_X86_REG_SS)

ROOT = Path(__file__).resolve().parents[1]


class PassiveClient(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as temp:
            out = Path(temp) / "ATHBCN.COM"
            subprocess.run(["nasm", "-f", "bin", "-o", str(out),
                            str(ROOT / "crates/ferric-ath-provider/asm/athbcn.asm")], check=True)
            cls.client = out.read_bytes()

    def run_client(self, tail=b"", status=7, reply=b"", resident=True, carry=False):
        vm = Uc(UC_ARCH_X86, UC_MODE_16)
        vm.mem_map(0, 0x100000)
        program, service = 0x2000, 0x3000
        for reg in (UC_X86_REG_CS, UC_X86_REG_SS):
            vm.reg_write(reg, program)
        vm.mem_write((program << 4) + 0x80, bytes([len(tail)]) + tail + b"\r")
        vm.mem_write((program << 4) + 0x100, self.client)
        vm.mem_write(service << 4, b"\xcd\xfe\xcb")
        seen, exits, output = [], [], bytearray()

        def interrupt(_, number, _data):
            reg = vm.reg_read
            ax = reg(UC_X86_REG_AX)
            if number == 0x2f:
                self.assertEqual((ax, reg(UC_X86_REG_BX)), (0x1684, 0xfd0a))
                vm.reg_write(UC_X86_REG_ES, service if resident else 0)
                vm.reg_write(UC_X86_REG_DI, 0)
            elif number == 0xfe:
                self.assertEqual(ax, 0x2b)
                seen.append(reg(UC_X86_REG_BX))
                address = (reg(UC_X86_REG_ES) << 4) + reg(UC_X86_REG_DI)
                vm.mem_write(address, reply)
                vm.reg_write(UC_X86_REG_AX, status)
                vm.reg_write(UC_X86_REG_EFLAGS, (reg(UC_X86_REG_EFLAGS) & ~1) | carry)
            elif number == 0x21 and ax >> 8 == 9:
                address = (reg(UC_X86_REG_DS) << 4) + reg(UC_X86_REG_DX)
                output.extend(vm.mem_read(address, 128).split(b"$", 1)[0])
            elif number == 0x21 and ax >> 8 == 2:
                output.append(reg(UC_X86_REG_DX) & 255)
            elif number == 0x21 and ax >> 8 == 0x4c:
                exits.append(ax & 255)
                vm.emu_stop()
            else:
                self.fail(f"unexpected interrupt {number:02x} AX={ax:04x}")

        vm.hook_add(UC_HOOK_INTR, interrupt)
        vm.emu_start((program << 4) + 0x100, 0, count=50000)
        self.assertEqual(len(exits), 1)
        return exits[0], seen, bytes(output)

    def test_modes_and_refusals(self):
        for tail,ch in [(b"",6),(b" 6 ",6),(b" 11",11),(b" 1",1),(b" All\t",0)]:
            code,sent,msg = self.run_client(tail, status=5)
            self.assertEqual((code,sent),(5,[ch]))
            self.assertNotIn(b"beacons=",msg)
        for tail in (b"0",b"12",b"100",b"6 7",b"ALLX",b"+6",b"000",b"6x"):
            self.assertEqual(self.run_client(tail)[:2],(1,[]))
        self.assertEqual(self.run_client(resident=False)[:2],(9,[]))
        self.assertEqual(self.run_client(carry=True)[:2],(6,[6]))

    def test_retained_result_keeps_rows_and_sanitizes_ssid(self):
        def row(mac,ssid):
            return bytes.fromhex(mac) + bytes([6, 42, 1, 1,len(ssid),0]) + ssid.ljust(32,b"\0")
        data = struct.pack("<BBBBIII",1,5,2,0,4294967295,3,2)
        data += row("02123456789a",b"My\x1bAP$") + row("02123456789b",b"")
        code,sent,msg = self.run_client(reply=data)
        self.assertEqual((code,sent),(7,[6]))
        self.assertIn(b"ATHBCN: status=7 listen=6 stage=5 rx=4294967295 ok=3 beacons=2 aps=2",msg)
        self.assertIn(b"ap-ch=6 raw-rssi=42 bssid=02:12:34:56:78:9A ssid=My?AP$",msg)
        self.assertIn(b"ssid=<hidden>",msg)
        self.assertIn(b"Arena retained",msg)

    def test_incomplete_not_relabelled_and_invalid_count_hidden(self):
        for stage,count in [(4,0),(5,17),(1,0)]:
            code,sent,msg=self.run_client(b"ALL",reply=struct.pack("<BBBBIII",1,stage,count,0,0,0,0))
            self.assertEqual((code,sent),(7,[0]))
            self.assertEqual(b"listen=1-11 stage=4" in msg,stage==4)
            self.assertNotIn(b"ap-ch=",msg)


if __name__ == "__main__":
    unittest.main()
