"""Build the actual .COMs and exercise their DOS ABI in Unicorn."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR, UC_HOOK_MEM_WRITE
from unicorn.x86_const import *

import decode_ramsnap as decoder

HERE = Path(__file__).resolve().parent
SEG = 0x2000
BASE = SEG << 4


class RamSnapTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as tmp:
            cls.binaries = []
            for case in range(4):
                out = Path(tmp) / "RAMSNAP.COM"
                subprocess.run(
                    [os.getenv("NASM", "nasm"), "-f", "bin", f"-DSNAP_CASE={case}",
                     "-o", str(out), str(HERE / "ramsnap.asm")], check=True,
                )
                cls.binaries.append(out.read_bytes())

    def execute(self, case, tail=b"", failure=None, tail_size=None):
        cpu = Uc(UC_ARCH_X86, UC_MODE_16)
        cpu.mem_map(BASE, 0x10000)
        code = self.binaries[case]
        start = BASE + 0x100
        owned = start + code.index(decoder.OLD)
        record = start + code.index(b"RSN1")
        self.assertEqual(owned + decoder.WIDTH, record)
        cpu.mem_write(start, code)
        cpu.mem_write(BASE + 0x80, bytes([len(tail) if tail_size is None else tail_size]) + tail)
        for reg in (UC_X86_REG_CS, UC_X86_REG_SS):
            cpu.reg_write(reg, SEG)
        cpu.reg_write(UC_X86_REG_SP, 0xFFFE)
        cpu.reg_write(UC_X86_REG_EFLAGS, 0x402)  # Enter with DF set.

        exit_codes, data, dos_calls = [], [], []
        observed_writes = []

        def watch_write(_cpu, _access, address, size, _value, _user):
            if BASE + 0xFFF0 <= address and address + size <= BASE + 0x10000:
                return  # ordinary segment setup and call stack
            self.assertTrue(
                owned <= address and address + size <= record
                or record + decoder.HEADER.size <= address
                and address + size <= record + decoder.SIZE,
                f"write outside owned slice/record: {address:x}+{size}",
            )
            observed_writes.append((address, size))

        def interrupt(cpu, number, _):
            self.assertEqual(number, 0x21)
            ax = cpu.reg_read(UC_X86_REG_AX)
            ah = ax >> 8
            dos_calls.append(ah)
            if ah == 0x40:
                self.assertEqual(cpu.reg_read(UC_X86_REG_BX), 1)
                self.assertEqual(cpu.reg_read(UC_X86_REG_DS), SEG)
                self.assertEqual(cpu.reg_read(UC_X86_REG_DX) + BASE, record)
                self.assertEqual(cpu.reg_read(UC_X86_REG_CX), decoder.SIZE)
                # All three snapshots must already be complete at the first DOS call.
                raw = bytes(cpu.mem_read(record, decoder.SIZE))
                decoder.decode(raw)
                flags = cpu.reg_read(UC_X86_REG_EFLAGS)
                cpu.reg_write(UC_X86_REG_EFLAGS, flags | 1 if failure == "carry" else flags & ~1)
                if failure != "carry":
                    count = decoder.SIZE - (failure == "short")
                    cpu.reg_write(UC_X86_REG_AX, count)
                    data.append(raw[:count])
            elif ah == 0x4C:
                exit_codes.append(ax & 0xFF)
                cpu.emu_stop()
            else:
                self.fail(f"unexpected DOS function {ah:x}")

        cpu.hook_add(UC_HOOK_INTR, interrupt)
        cpu.hook_add(UC_HOOK_MEM_WRITE, watch_write)
        cpu.emu_start(start, BASE + 0x10000, count=5000)
        self.assertEqual(len(exit_codes), 1)
        return exit_codes[0], b"".join(data), dos_calls, observed_writes

    def test_four_synthetic_cases(self):
        for case, offsets in enumerate((list(range(8, 18)), [], [], [8])):
            with self.subTest(case=case):
                code, raw, calls, _ = self.execute(case, b" \t ")
                self.assertEqual((code, calls), (0, [0x40, 0x4C]))
                self.assertEqual(decoder.decode(raw), dict(
                    case=case, verdict=decoder.CASES[case][2],
                    dma_qualified=False, changed_offsets=offsets,
                ))

    def test_reject_address_or_malformed_tail_before_capture(self):
        for tail, size in ((b" 0x0EFF0000", None), (b" " * 126, 127), (b"\x00", None)):
            with self.subTest(tail=tail, size=size):
                self.assertEqual(self.execute(0, tail, tail_size=size), (2, b"", [0x4C], []))

    def test_output_errors_never_succeed_or_retry(self):
        for failure in ("carry", "short"):
            with self.subTest(failure=failure):
                code, raw, calls, _ = self.execute(0, failure=failure)
                self.assertEqual((code, calls), (3, [0x40, 0x4C]))
                self.assertEqual(len(raw), 0 if failure == "carry" else decoder.SIZE - 1)

    def test_decoder_rejects_corrupt_and_mislabelled_records(self):
        _, raw, _, _ = self.execute(0)
        changed_indices = (0, 4, 5, 6, 8, 72, 136, len(raw) - 1)
        bad = [raw[:-1], raw + b"x"]
        for index in changed_indices:
            altered = bytearray(raw)
            altered[index] ^= 1
            bad.append(altered)
        for record in bad:
            with self.subTest(record=record[:10]):
                with self.assertRaises(ValueError):
                    decoder.decode(record)


if __name__ == "__main__":
    unittest.main()
