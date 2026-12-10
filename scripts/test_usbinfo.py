"""Execute the USBINFO DOS client against fixture Jemm replies (NASM/Unicorn)."""
from pathlib import Path
import subprocess
import tempfile
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR
from unicorn.x86_const import (
    UC_X86_REG_AX, UC_X86_REG_BX, UC_X86_REG_EBX, UC_X86_REG_CS,
    UC_X86_REG_DI, UC_X86_REG_DS, UC_X86_REG_DX, UC_X86_REG_EFLAGS,
    UC_X86_REG_ES, UC_X86_REG_SS, UC_X86_REG_SP,
)

ROOT = Path(__file__).resolve().parents[1]


class UsbInfo(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "USBINFO.COM"
            subprocess.run(["nasm", "-f", "bin", "-o", str(output),
                            str(ROOT / "crates/ferric-usb-provider/asm/usbinfo.asm")], check=True)
            cls.binary = output.read_bytes()
            subprocess.run(["nasm", "-f", "bin", "-o", str(output),
                            str(ROOT / "crates/ferric-usb-provider/asm/usbprep.asm")], check=True)
            cls.prep = output.read_bytes()

    def run_info(self, *, resident=True, version=1, device=0xfd0c, status=0,
                 marker=None, counts=0x0001_0002, carry=False, prepare=False):
        vm = Uc(UC_ARCH_X86, UC_MODE_16)
        vm.mem_map(0, 0x100000)
        binary = self.prep if prepare else self.binary
        if marker is None:
            marker = 0x5550 if prepare else 0x5549
        vm.mem_write(0x20100, binary)
        vm.mem_write(0x30000, b"\xcd\xfe\xcb")
        vm.reg_write(UC_X86_REG_CS, 0x2000)
        vm.reg_write(UC_X86_REG_SS, 0x2000)
        vm.reg_write(UC_X86_REG_SP, 0xfffe)
        calls, output, exit_codes = [], [], []

        def interrupt(_, number, _data):
            ax = vm.reg_read(UC_X86_REG_AX)
            if number == 0x2f:
                self.assertEqual(ax, 0x1684)
                self.assertEqual(vm.reg_read(UC_X86_REG_BX), 0xfd0c)
                vm.reg_write(UC_X86_REG_DI, 0)
                vm.reg_write(UC_X86_REG_ES, 0x3000 if resident else 0)
            elif number == 0xfe:
                calls.append(ax)
                vm.reg_write(UC_X86_REG_EFLAGS, (vm.reg_read(UC_X86_REG_EFLAGS) & ~1) | int(carry))
                if ax == 0:
                    vm.reg_write(UC_X86_REG_AX, version)
                    vm.reg_write(UC_X86_REG_BX, device)
                else:
                    self.assertEqual(ax, 2 if prepare else 1)
                    if prepare:
                        # The client passes its own aligned, zeroed in-image
                        # arena rather than accepting an arbitrary pointer.
                        lin = vm.reg_read(UC_X86_REG_BX) << 4
                        self.assertGreaterEqual(lin, 0x20100)
                        self.assertEqual(lin + 16384, 0x20100 + len(binary))
                        self.assertEqual(bytes(vm.mem_read(lin, 16384)), bytes(16384))
                    vm.reg_write(UC_X86_REG_AX, status)
                    vm.reg_write(UC_X86_REG_EBX, counts)
                    vm.reg_write(UC_X86_REG_DX, marker)
            else:
                self.assertEqual(number, 0x21)
                if ax >> 8 == 9:
                    offset = (vm.reg_read(UC_X86_REG_DS) << 4) + vm.reg_read(UC_X86_REG_DX)
                    output.append(bytes(vm.mem_read(offset, 80)).split(b"$", 1)[0])
                elif ax >> 8 == 2:
                    output.append(bytes([vm.reg_read(UC_X86_REG_DX) & 0xff]))
                elif ax >> 8 in (0x31, 0x4c):
                    if prepare and (ax & 255) == 7:
                        self.assertEqual(ax >> 8, 0x31)
                        self.assertEqual(vm.reg_read(UC_X86_REG_DX) * 16, len(binary) + 0x100)
                    else:
                        self.assertEqual(ax >> 8, 0x4c)
                    exit_codes.append(ax & 255)
                    vm.emu_stop()
                else:
                    self.fail(f"unexpected DOS service {ax:04x}")
        vm.hook_add(UC_HOOK_INTR, interrupt)
        vm.emu_start(0x20100, 0x20100 + len(binary), count=10000)
        self.assertEqual(len(exit_codes), 1)
        return exit_codes[0], calls, b"".join(output)

    def test_inventory_displays_both_word_counts(self):
        self.assertEqual(self.run_info(), (0, [0, 1], b"USBINFO: status=0 ohci=0002 ehci=0001\r\n"))

    def test_no_resident_does_not_dispatch(self):
        self.assertEqual(self.run_info(resident=False)[:2], (9, []))

    def test_wrong_service_or_carry_refuses_before_inventory(self):
        for kwargs in (dict(version=2), dict(device=0xfd01), dict(carry=True)):
            with self.subTest(kwargs=kwargs):
                self.assertEqual(self.run_info(**kwargs)[:2], (5, [0]))

    def test_refused_malformed_and_out_of_range_inventory(self):
        for kwargs in (dict(status=5), dict(marker=0), dict(counts=257), dict(counts=257 << 16)):
            with self.subTest(kwargs=kwargs):
                self.assertEqual(self.run_info(**kwargs)[:2], (5, [0, 1]))

    def test_prepare_clean_statuses_exit_and_preserve_the_command_result(self):
        for status in (0, 1, 2, 3, 4, 5):
            self.assertEqual(self.run_info(prepare=True, status=status),
                             (status, [0, 2], f"USBPREP: status={status}\r\n".encode()))

    def test_prepare_uncertainty_retains_the_client_arena(self):
        for kwargs in (dict(status=7), dict(marker=0), dict(status=6), dict(status=8)):
            self.assertEqual(self.run_info(prepare=True, **kwargs),
                             (7, [0, 2], b"USBPREP: status=7\r\n"))

if __name__ == "__main__":
    unittest.main()
