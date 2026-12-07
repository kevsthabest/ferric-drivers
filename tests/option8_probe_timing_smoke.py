"""Offline real-mode CPU rehearsal; DOS calls and PCI ports are emulated."""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from unicorn import (Uc, UC_ARCH_X86, UC_HOOK_CODE, UC_HOOK_INSN, UC_HOOK_INTR,
                     UC_HOOK_MEM_READ, UC_MODE_16)
from unicorn.x86_const import (UC_X86_INS_IN, UC_X86_INS_OUT, UC_X86_REG_AX,
                               UC_X86_REG_BX, UC_X86_REG_CS, UC_X86_REG_CX,
                               UC_X86_REG_DS, UC_X86_REG_DX, UC_X86_REG_EFLAGS,
                               UC_X86_REG_ES, UC_X86_REG_IP, UC_X86_REG_SP,
                               UC_X86_REG_SS)

ROOT = Path(__file__).resolve().parents[1]
SOURCES = {
    "pci": "crates/ferric-ath-provider/asm/pcievid.asm",
    "cardbus": "crates/cbprobe/asm/cbprobe.asm",
}
SEG = 0x1000
ENTRY = SEG * 16 + 0x100
LATCH = 0x81234560
TICK_ADDR = 0x46C
TRAILER = re.compile(rb"TIM1 ([0-9A-F]{8}) ([0-9A-F]{8})\r\n")
NASM = "nasm"


def execute(binary, *, present=True, ticks=(1, 2), write_failure=None,
            milestone_offsets=None, milestones=None, witness_fixture=None):
    emu = Uc(UC_ARCH_X86, UC_MODE_16)
    emu.mem_map(0, 0x40000)
    emu.mem_write(ENTRY, binary)
    for reg in (UC_X86_REG_CS, UC_X86_REG_DS, UC_X86_REG_ES, UC_X86_REG_SS):
        emu.reg_write(reg, SEG)
    emu.reg_write(UC_X86_REG_IP, 0x100)
    emu.reg_write(UC_X86_REG_SP, 0xFFFE)
    emu.reg_write(UC_X86_REG_EFLAGS, 0x202)
    output = bytearray()
    exit_code = None
    latch = LATCH
    events, port_trace = [], []
    clock = iter(ticks)
    fixture_at = None
    if witness_fixture is not None:
        signature = b"OWLAB1TRACE"
        offset = binary.index(signature) + len(signature)
        assert binary.count(signature) == 1
        fixture_at = ENTRY + offset
        if witness_fixture.get("arm", True):
            emu.mem_write(fixture_at, (0x31574F21).to_bytes(4, "little"))
        if "preseed" in witness_fixture:
            emu.mem_write(fixture_at+8, witness_fixture["preseed"].to_bytes(2, "little"))
        clock = iter(range(100, 700))
        reference = iter(range(10_000, 1_000_000, 4))

        def reference_read(uc, access, address, size, value, data):
            assert address == fixture_at+4 and size == 4
            uc.mem_write(address, next(reference).to_bytes(4, "little"))
            events.append("fixture_ref")

        emu.hook_add(UC_HOOK_MEM_READ, reference_read, begin=fixture_at+4, end=fixture_at+7)

    def tick_read(uc, access, address, size, value, data):
        assert address == TICK_ADDR and size == 4
        uc.mem_write(TICK_ADDR, next(clock).to_bytes(4, "little"))
        events.append("tick")

    def pci_in(uc, port, size, data):
        assert size == 4 and port in (0xCF8, 0xCFC)
        port_trace.append(("in", port, latch))
        if port == 0xCF8:
            return latch
        events.append("pci")
        bdf = (latch >> 8) & 0xFFFF
        devices = {0, 1, 2, 8, 16, 17, 18, 24, 32, 40, 48, 56, 64, 72,
                   80, 88, 96, 104, 112, 120, 128, 136, 137, 144, 152,
                   160, 168, 176}
        if not present or bdf not in devices:
            return 0xFFFFFFFF
        if latch & 0xFC == 0:
            return 0x06171179 if bdf in (136, 137) else 0x12348086
        return 0

    def pci_out(uc, port, size, value, data):
        nonlocal latch
        assert size == 4 and port == 0xCF8, "unexpected port write"
        port_trace.append(("out", port, value))
        latch = value

    def interrupt(uc, number, data):
        nonlocal exit_code
        assert number == 0x21
        ax = uc.reg_read(UC_X86_REG_AX)
        dx = uc.reg_read(UC_X86_REG_DX)
        ptr = uc.reg_read(UC_X86_REG_DS) * 16 + dx
        if ax >> 8 == 2:
            output.append(dx & 0xFF)
        elif ax >> 8 == 9:
            output.extend(bytes(uc.mem_read(ptr, 256)).split(b"$", 1)[0])
        elif ax >> 8 == 0x40:
            events.append("trailer")
            assert uc.reg_read(UC_X86_REG_BX) == 1
            count = uc.reg_read(UC_X86_REG_CX)
            assert count == 24
            flags = uc.reg_read(UC_X86_REG_EFLAGS)
            if write_failure == "carry":
                uc.reg_write(UC_X86_REG_EFLAGS, flags | 1)
            else:
                uc.reg_write(UC_X86_REG_EFLAGS, flags & ~1)
                written = count - 1 if write_failure == "short" else count
                output.extend(uc.mem_read(ptr, written))
                uc.reg_write(UC_X86_REG_AX, written)
        elif ax >> 8 == 0x4C:
            exit_code = ax & 0xFF
            emu.emu_stop()
        else:
            raise AssertionError(f"unexpected DOS service: {ax:04x}")

    emu.hook_add(UC_HOOK_MEM_READ, tick_read, begin=TICK_ADDR, end=TICK_ADDR+3)
    emu.hook_add(UC_HOOK_INSN, pci_in, None, 1, 0, UC_X86_INS_IN)
    emu.hook_add(UC_HOOK_INSN, pci_out, None, 1, 0, UC_X86_INS_OUT)
    emu.hook_add(UC_HOOK_INTR, interrupt)
    if milestone_offsets is not None:
        if milestones is None:
            raise ValueError('milestone sink required')

        def at_milestone(uc, address, size, _):
            milestones.append((milestone_offsets[address - ENTRY], len(port_trace)))
            events.append('milestone')

        for offset in milestone_offsets:
            if type(offset) is not int or not 0 <= offset < len(binary):
                raise ValueError('milestone outside binary')
            emu.hook_add(UC_HOOK_CODE, at_milestone, begin=ENTRY+offset, end=ENTRY+offset)
    emu.emu_start(ENTRY, 0x30000, timeout=8_000_000, count=3_000_000)
    assert exit_code is not None and latch == LATCH
    if fixture_at is not None:
        witness_fixture['raw'] = bytes(emu.mem_read(fixture_at+8, 3 + 256*16))
    return bytes(output), exit_code, events, port_trace


class InlineMarkerSmoke(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.probe = {}
        for name, source in SOURCES.items():
            for timed in (False, True):
                target = Path(tmp.name) / f"{name}{int(timed)}.com"
                cmd = [NASM, "-f", "bin", "-o", str(target)]
                if timed:
                    cmd += ["-DOPTION8_PROBE_TIMING=1"]
                subprocess.run(cmd + [source], cwd=ROOT, check=True)
                cls.probe[name, timed] = target.read_bytes()

    def assert_same_probe(self, name, present, ticks):
        plain, code, before, ports = execute(self.probe[name, False], present=present)
        marked, code2, after, ports2 = execute(self.probe[name, True],
                                               present=present, ticks=ticks)
        self.assertEqual((code, code2), (0, 0))
        self.assertEqual(ports, ports2)
        self.assertEqual(after, ["tick", *before, "tick", "trailer"])
        self.assertEqual(marked[:-24], plain)
        self.assertEqual(tuple(int(v, 16) for v in TRAILER.fullmatch(marked[-24:]).groups()),
                         ticks)

    def test_normal_builds_match_the_reviewed_option8_pins(self):
        expected = {
            "pci": (414, "b3553a8dca1fc5e888e72e4305c7cd5e48ad0808bbeb6dee941bec917e0ff478"),
            "cardbus": (1177, "cb91e1811fb4668896bb3998592cf44f0d9a7fc75185f239396bc7f508510997"),
        }
        for name, pin in expected.items():
            binary = self.probe[name, False]
            self.assertEqual((len(binary), sha256(binary).hexdigest()), pin)

    def test_full_four_capture_sequence_with_present_devices(self):
        for name, ticks in (("pci", (1000, 1077)), ("pci", (1182, 1262)),
                            ("pci", (1546, 1632)), ("cardbus", (1634, 1704))):
            with self.subTest(name=name, ticks=ticks):
                self.assert_same_probe(name, True, ticks)

    def test_no_devices_and_raw_rollover_are_not_rewritten(self):
        for name in SOURCES:
            with self.subTest(name=name):
                self.assert_same_probe(name, False, (0x1800AF, 0))

    def test_failed_and_short_trailer_writes_refuse(self):
        for name in SOURCES:
            for failure in ("carry", "short"):
                with self.subTest(name=name, failure=failure):
                    data, code, _, _ = execute(self.probe[name, True], present=False,
                                                write_failure=failure)
                    self.assertEqual(code, 1)
                    self.assertIsNone(TRAILER.fullmatch(data[-24:]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--nasm", default="nasm")
    NASM = parser.parse_args().nasm
    unittest.main(argv=[__file__], verbosity=2)
