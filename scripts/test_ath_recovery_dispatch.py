"""Exercise the assembled recovery/IRQ11 boundary with mocked Rust and Jemm."""
import re
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_INSN
from unicorn.x86_const import (
    UC_X86_INS_OUT, UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EFLAGS,
)

ROOT = Path(__file__).resolve().parents[1]
BASE = 0x1000
CLIENT = 0x18000
ORIGINAL = 0x1f000
RETURN = 0x18500


class Boundary(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        source = (ROOT / "crates/ferric-ath-provider/asm/ath_jlm.asm").read_text()
        cmd = "\n".join(re.findall(r"^%define CLIENT_.*$", source, re.M))
        recover = source.split("\n.recover:\n", 1)[1].split("\n%endif\n.stop:", 1)[0]
        irq = source.split("\n_irq11_hookproc:\n", 1)[1].split("\n dd timer_oldvec", 1)[0]
        stack = source.split("\nowned_arena_end:\n", 1)[1].split("\nsection .text", 1)[0]
        asm = f"""bits 32
cpu 386
org {BASE}
%define FOREGROUND_AUTO_REVIEW 1
%define PACKET_BENCH 1
{cmd}
dd dispatch, irq, vector_ok, net_in_upcall, pkt_r0_active, pending, called, drained
dd saved_esp, entry_esp, entry_flags, returned_generation, recover_r0_stack_top, irq_esp
dd ath_r0_stack, ath_r0_stack_top, poll_r0_stack, poll_r0_stack_top, recover_r0_stack
dispatch:
 pushfd
 cli
.recover:
{recover}
.done:
 popfd
 ret
irq:
{irq}
packet_owns_vector:
 mov eax,[vector_ok]
 ret
ath_dos_recovery_profile:
 jmp ath_dos_recover
ath_dos_recovery_generation:
 mov eax,[returned_generation]
 mov edx,0x12345678
 ret
ath_dos_recover:
 inc dword [called]
 mov [entry_esp],esp
 pushfd
 pop dword [entry_flags]
 mov dword [pending],1
 xor eax,eax
 ret
ath_irq_ack:
 mov [irq_esp],esp
 xor eax,eax
 xchg eax,[pending]
 ret
_net_drain_upcalls:
 inc dword [drained]
 ret
vector_ok: dd 1
net_in_upcall: dd 0
pending: dd 0
called: dd 0
drained: dd 0
entry_esp: dd 0
entry_flags: dd 0
irq_esp: dd 0
returned_generation: dd 0x9abcdef0
saved_esp equ recover_saved_esp
{stack}
"""
        with tempfile.TemporaryDirectory() as d:
            src, img = Path(d, "test.asm"), Path(d, "test.bin")
            src.write_text(re.sub(r"resb (\d+)", r"times \1 db 0", asm.replace("alignb", "align").replace("resd 1", "dd 0")))
            subprocess.run(["nasm", "-f", "bin", "-o", str(img), str(src)], check=True)
            cls.image = img.read_bytes()
        keys = "dispatch irq vector busy packet pending called drained saved entry flags generation top irq_esp ath ath_top poll poll_top recover".split()
        cls.address = dict(zip(keys, struct.unpack_from("<19I", cls.image), strict=True))

    def setUp(self):
        self.vm = Uc(UC_ARCH_X86, UC_MODE_32)
        self.vm.mem_map(0, 0x20000)
        self.vm.mem_write(BASE, self.image)
        self.vm.reg_write(UC_X86_REG_EBP, CLIENT)
        self.out = []
        self.vm.hook_add(UC_HOOK_INSN, lambda vm, port, size, value, _: self.out.append((port, size, value)),
                         None, 1, 0, UC_X86_INS_OUT)

    def setword(self, address, value):
        self.vm.mem_write(address, struct.pack("<I", value))

    def word(self, address):
        return struct.unpack("<I", self.vm.mem_read(address, 4))[0]

    def run_entry(self, label):
        self.setword(ORIGINAL, RETURN)
        self.vm.reg_write(UC_X86_REG_ESP, ORIGINAL)
        self.vm.reg_write(UC_X86_REG_EFLAGS, 0x202)
        self.vm.emu_start(self.address[label], RETURN, count=300)
        self.assertEqual(self.vm.reg_read(UC_X86_REG_ESP), ORIGINAL + 4)
        self.assertEqual(self.vm.reg_read(UC_X86_REG_EFLAGS) & 0x200, 0x200)

    def test_review_stack_headroom_and_saved_pointer_position(self):
        addr = self.address
        for lower, upper in (("ath", "ath_top"), ("poll", "poll_top"), ("recover", "top")):
            self.assertEqual(addr[upper] - addr[lower], 16 * 1024)
            self.assertEqual(addr[upper] % 16, 0)
        self.assertEqual(addr["top"], addr["saved"])
        self.assertLessEqual(addr["poll_top"], addr["recover"])

    def test_pending_irq_after_return_and_unowned_irq_chain(self):
        self.setword(CLIENT+16, 0x5257)
        self.run_entry("dispatch")
        self.assertEqual(self.word(CLIENT+28), 0)
        self.assertEqual(self.word(self.address["called"]), 1)
        self.assertEqual(self.word(self.address["entry"])+20, self.address["top"])
        self.assertEqual(self.word(self.address["entry"]) % 16, 12)
        self.assertEqual(self.word(self.address["flags"]) & 0x200, 0)
        self.assertEqual(self.word(self.address["pending"]), 1)
        saved = self.word(self.address["saved"])
        self.run_entry("irq")
        self.assertEqual(self.word(self.address["saved"]), saved)
        self.assertEqual(self.word(self.address["irq_esp"]) % 16, 12)
        self.assertEqual(self.word(self.address["drained"]), 1)
        self.assertEqual(self.out, [(0xa0, 1, 0x20), (0x20, 1, 0x20)])
        self.assertEqual(self.vm.reg_read(UC_X86_REG_EFLAGS) & 1, 0)
        self.run_entry("irq")
        self.assertEqual(self.word(self.address["drained"]), 1)
        self.assertEqual(len(self.out), 2)
        self.assertEqual(self.vm.reg_read(UC_X86_REG_EFLAGS) & 1, 1)

    def test_packet_owner_and_active_upcall_refuse_before_recovery(self):
        self.setword(CLIENT+16, 0x5257)
        self.setword(self.address["vector"], 0)
        self.run_entry("dispatch")
        self.assertEqual(self.word(CLIENT+28), 0xaa010005)
        self.setword(self.address["vector"], 1)
        self.setword(self.address["busy"], 1)
        self.run_entry("dispatch")
        self.assertEqual(self.word(CLIENT+28), 2)
        self.assertEqual(self.word(self.address["called"]), 0)


if __name__ == "__main__":
    unittest.main()
