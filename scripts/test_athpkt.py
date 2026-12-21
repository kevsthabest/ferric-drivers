"""Run real ATHPKT.COM and its real-mode bridge against a fake Jemm resident.

No card, authentication, IRQs, timer delivery, or radio I/O are modeled.
"""
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_MODE_32, UC_HOOK_INTR
from unicorn.x86_const import (UC_X86_REG_AX, UC_X86_REG_BX, UC_X86_REG_CS,
                              UC_X86_REG_CX, UC_X86_REG_DI, UC_X86_REG_DS,
                              UC_X86_REG_DX, UC_X86_REG_ES, UC_X86_REG_EFLAGS,
                              UC_X86_REG_IP, UC_X86_REG_SP, UC_X86_REG_SS,
                              UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP,
                              UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
ASM = ROOT / "crates/ferric-ath-provider/asm"


class PacketClient(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as tmp:
            cls.code = {}
            for name in ("athpkt", "athstub", "athnet"):
                out = Path(tmp) / name
                subprocess.run(["nasm", "-f", "bin", "-o", str(out), str(ASM / f"{name}.asm")], check=True)
                cls.code[name] = out.read_bytes()

    def run_client(self, resident=True, ready=True, marker=0x5758, signature=True,
                   failing_func=None, mac=b"\x02wxyz\x00", telemetry=False):
        program, service, stub = 0x2000, 0x3000, 0x4000
        vm = Uc(UC_ARCH_X86, UC_MODE_16)
        vm.mem_map(0, 0x100000)
        for r in (UC_X86_REG_CS, UC_X86_REG_DS, UC_X86_REG_SS):
            vm.reg_write(r, program)
        vm.reg_write(UC_X86_REG_SP, 0xfffe)
        start = (program << 4) + 0x100
        vm.mem_write(start, self.code["athnet" if telemetry else "athpkt"])
        vm.mem_write(service << 4, b"\xcd\xfe\xcb")
        vm.mem_write(stub << 4, self.code["athstub"])
        vm.mem_write((stub << 4) + 0xc, struct.pack("<H", stub))
        if not signature:
            vm.mem_write((stub << 4) + 3, b"NOT DRVR")
        funcs, dot, output = [], [], bytearray()

        def interrupt(_, number, _data):
            def g(r): return vm.reg_read(r)
            def s(r,v): vm.reg_write(r,v)
            def c(carry): s(UC_X86_REG_EFLAGS, (g(UC_X86_REG_EFLAGS) & ~1) | carry)
            ax = g(UC_X86_REG_AX)
            if number == 0x2f:
                self.assertEqual((ax,g(UC_X86_REG_BX)),(0x1684,0xfd0a))
                s(UC_X86_REG_ES, service if resident else 0)
                s(UC_X86_REG_DI, 0)
            elif number == 0xfe:
                self.assertEqual(ax,0x2d if telemetry else 0x2c)
                dot.append("owner-query")
                if telemetry and ready:
                    sample = [15,14,1,1,0,0,0,0xab0a02,25,4,1,3,0,0,0,0,1,0]
                    vm.mem_write((g(UC_X86_REG_ES)<<4)+g(UC_X86_REG_DI),struct.pack("<18I",*sample))
                s(UC_X86_REG_AX,(0 if ready else 5) if telemetry else int(ready))
                s(UC_X86_REG_BX,marker)
                if not telemetry:
                    s(UC_X86_REG_CX,0x85)
                c(False)
            elif number == 0x60:
                # Unicorn reports software INT without dispatching the IVT.
                # Build the actual IRET frame; athstub.asm runs unmodified.
                sp = (g(UC_X86_REG_SP)-6)&0xffff
                data = struct.pack("<HHH",g(UC_X86_REG_IP),g(UC_X86_REG_CS),g(UC_X86_REG_EFLAGS)&0xffff)
                vm.mem_write((g(UC_X86_REG_SS)<<4)+sp,data)
                s(UC_X86_REG_SP,sp)
                s(UC_X86_REG_CS,stub)
                s(UC_X86_REG_IP,0)
            elif number == 0xf1:
                self.assertEqual(g(UC_X86_REG_SS),stub)
                funcs.append(ax)
                if ax == failing_func:
                    c(True)
                elif ax == 0x01ff:
                    s(UC_X86_REG_AX,0x102)
                    s(UC_X86_REG_CX,0x100)
                    s(UC_X86_REG_DS,stub)
                    c(False)
                elif ax == 0x0600:
                    self.assertEqual((g(UC_X86_REG_BX),g(UC_X86_REG_CX)),(0,6))
                    vm.mem_write((g(UC_X86_REG_ES)<<4)+g(UC_X86_REG_DI),mac)
                    c(False)
                else:
                    self.fail(f"unexpected packet command {ax:04x}")
            elif number == 0x21 and ax == 0x3560:
                s(UC_X86_REG_ES,stub)
                s(UC_X86_REG_BX,0)
            elif number == 0x21 and ax>>8==9:
                addr=(g(UC_X86_REG_DS)<<4)+g(UC_X86_REG_DX)
                output.extend(vm.mem_read(addr,128).split(b"$",1)[0])
            elif number == 0x21 and ax>>8==2:
                output.append(g(UC_X86_REG_DX)&255)
            elif number == 0x21 and ax>>8==0x4c:
                dot.append(ax&255)
                vm.emu_stop()
            else:
                self.fail(f"unexpected INT {number:02x} AX {ax:04x}")
        vm.hook_add(UC_HOOK_INTR, interrupt)
        vm.emu_start(start, 0, count=50000)
        self.assertIsInstance(dot[-1],int)
        name = "ATHNET" if telemetry else "ATHPKT"
        self.assertIn(f"{name}: status={dot[-1]}".encode(),output)
        if not telemetry:
            if resident and marker == 0x5758:
                self.assertIn(b"a1=85",output)
            else:
                self.assertNotIn(b"a1=",output)
        self.assertEqual(vm.reg_read(UC_X86_REG_SS),program)
        return (dot[-1], funcs, bytes(output)) if telemetry else (dot[-1], funcs)

    def test_telemetry_snapshot_values_and_no_packet_driver_calls(self):
        code, funcs, output = self.run_client(telemetry=True, marker=0x5759)
        self.assertEqual((code, funcs),(0, []))
        self.assertIn(b"tx=0000000F ok=0000000E retry=00000001",output)
        self.assertIn(b"last-fail0=00AB0A02",output)
        self.assertIn(b"rx-poll=00000019 done=00000004 ok=00000001 crc=00000003",output)
        self.assertIn(b"rx-delivered=00000001",output)

    def test_telemetry_does_not_print_untrusted_reply_or_no_owner_data(self):
        for args, code in [({"marker":1},1), ({"marker":0x5759,"ready":False},5),
                           ({"resident":False},9)]:
            result, funcs, output = self.run_client(telemetry=True, **args)
            self.assertEqual((result,funcs),(code,[]))
            self.assertNotIn(b"rx-poll=",output)

    def test_valid_two_calls_via_real_stub(self):
        self.assertEqual(self.run_client(),(0,[0x01ff,0x0600]))

    def test_admission_before_touching_packet_driver(self):
        self.assertEqual(self.run_client(resident=False),(9,[]))
        self.assertEqual(self.run_client(ready=False),(5,[]))
        self.assertEqual(self.run_client(marker=1),(5,[]))
        self.assertEqual(self.run_client(signature=False),(1,[]))

    def test_real_stub_propagates_error_and_invalid_address_refused(self):
        self.assertEqual(self.run_client(failing_func=0x01ff),(1,[0x01ff]))
        self.assertEqual(self.run_client(failing_func=0x0600),(1,[0x01ff,0x0600]))
        self.assertEqual(self.run_client(mac=b"\0"*6),(1,[0x01ff,0x0600]))

class PacketInstall(unittest.TestCase):
    """Execute packet_install's actual 386 instructions with mock VMM calls."""
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "out").mkdir()
            subprocess.run(["nasm", "-f", "bin", "-o", str(d / "out/athstub.bin"),
                            str(ASM / "athstub.asm")], check=True)
            subprocess.run(["nasm", "-DPACKET_BENCH=1", "-f", "elf32", "-o", "driver.o",
                            str(ASM / "ath_jlm.asm")], cwd=d, check=True)
            (d / "mock.asm").write_text(
                "bits 32\nsection .text\nglobal ath_packet_ready,ath_stub_validate,ath_packet_busy,ath_packet_api,ath_upcall_next,ath_irq_enable,ath_timer_tick,ath_irq_ack\n"
                "ath_packet_ready: mov eax,[0x5000]\nret\n"
                "ath_stub_validate: mov eax,1\nret\n"
                "ath_packet_busy: xor eax,eax\nret\n"
                "ath_packet_api: mov [0x5004],esp\nret\n"
                "ath_upcall_next: mov [0x5008],esp\nxor eax,eax\nret\n"
                "ath_irq_enable: mov eax,[esp+4]\nmov [0x500c],eax\nret\n"
                "ath_timer_tick: mov [0x5010],esp\nret\n"
                "ath_irq_ack: mov eax,[0x5014]\nret\n")
            subprocess.run(["nasm","-f","elf32","-o","mock.o","mock.asm"],cwd=d,check=True)
            subprocess.run(["ld","-m","elf_i386","-e","DllMain","-Ttext=0x20000",
                            "--section-start=.data=0x30000","--unresolved-symbols=ignore-all",
                            "-o","driver.elf","driver.o","mock.o"],cwd=d,check=True)
            subprocess.run(["objcopy","-O","binary","driver.elf","driver.bin"],cwd=d,check=True)
            cls.binary = (d / "driver.bin").read_bytes()
            cls.symbols = {parts[2]:int(parts[0],16)
                           for line in subprocess.check_output(["nm","-n","driver.elf"],cwd=d,text=True).splitlines()
                           if len(parts := line.split()) == 3}

    def run_install(self, *, ready=True, occupied=False, race=False):
        vm = Uc(UC_ARCH_X86,UC_MODE_32)
        vm.mem_map(0,0x100000)
        vm.mem_write(0x20000,self.binary)
        vm.mem_write(0x5000,struct.pack("<I",ready))
        vm.mem_write(0x60003,b"PKT DRVR")
        vm.mem_write(0x6000c,struct.pack("<H",0x6000))
        vm.mem_write(0x180,struct.pack("<I",0x70000000))
        if occupied:
            vm.mem_write(0x70003,b"PKT DRVR")
        vm.mem_write(0x10010,struct.pack("<I",0x6000))  # V86 EBX
        vm.reg_write(UC_X86_REG_EBP,0x10000)
        vm.reg_write(UC_X86_REG_ESP,0x80000)
        vm.mem_write(0x80000,struct.pack("<I",0x90000))
        calls=[]
        def interrupt(_,number,_data):
            self.assertEqual(number,0x20)
            eip=vm.reg_read(UC_X86_REG_EIP)
            service,device=struct.unpack("<HH",vm.mem_read(eip,4))
            calls.append((device,service))
            self.assertIn((device,service),[(1,4),(1,0x24),(0xfd0b,3),(0xfd0b,4)])
            if race and calls.count((1,4))==2:
                vm.mem_write(0x180,struct.pack("<I",0x71000000))
            vm.reg_write(UC_X86_REG_EAX,0)
            vm.reg_write(UC_X86_REG_EFLAGS,vm.reg_read(UC_X86_REG_EFLAGS)&~1)
            vm.reg_write(UC_X86_REG_EIP,eip+4)
        vm.hook_add(UC_HOOK_INTR,interrupt)
        vm.emu_start(self.symbols["packet_install"],0x90000,count=50000)
        self.assertEqual(vm.reg_read(UC_X86_REG_EIP),0x90000)
        stub_segment=struct.unpack("<I",vm.mem_read(self.symbols["stub_segment"],4))[0]
        return vm.reg_read(UC_X86_REG_EAX),struct.unpack("<I",vm.mem_read(0x180,4))[0],stub_segment,calls

    def test_link_gate_and_incumbent_signature_do_not_claim_or_write(self):
        self.assertEqual(self.run_install(ready=False),(5,0x70000000,0,[]))
        self.assertEqual(self.run_install(occupied=True),(2,0x70000000,0,[]))

    def test_owners_are_installed_only_after_both_claims_and_hooks(self):
        self.assertEqual(self.run_install(),(0,0x60000000,0x6000,
                         [(0xfd0b,3),(0xfd0b,3),(1,4),(1,4)]))

    def test_changed_incumbent_is_not_overwritten_and_admission_unwinds(self):
        self.assertEqual(self.run_install(race=True),(2,0x71000000,0,
                         [(0xfd0b,3),(0xfd0b,3),(1,4),(1,4),
                          (1,0x24),(1,0x24),(0xfd0b,4),(0xfd0b,4)]))

    def run_hook(self, name, *, owner=True, recursive=False):
        vm=Uc(UC_ARCH_X86,UC_MODE_32)
        vm.mem_map(0,0x100000)
        vm.mem_write(0x20000,self.binary)
        vm.mem_write(0x180,struct.pack("<I",0x60000000 if owner else 0x70000000))
        vm.mem_write(self.symbols["stub_segment"],struct.pack("<I",0x6000))
        vm.mem_write(self.symbols["pkt_r0_active"],struct.pack("<I",int(recursive)))
        vm.reg_write(UC_X86_REG_EBP,0x10000)
        vm.reg_write(UC_X86_REG_ESP,0x80000)
        vm.mem_write(0x80000,struct.pack("<I",0x90000))
        vm.emu_start(self.symbols[name],0x90000,count=50000)
        self.assertEqual(vm.reg_read(UC_X86_REG_EIP),0x90000)
        self.assertEqual(vm.reg_read(UC_X86_REG_ESP),0x80004)
        pkt,rx,_,tick=struct.unpack("<IIII",vm.mem_read(0x5004,16))
        chain=vm.reg_read(UC_X86_REG_EFLAGS)&1
        client_cf=struct.unpack("<I",vm.mem_read(0x10000+48,4))[0]&1
        return pkt,rx,tick,chain,client_cf

    def test_guarded_hooks_use_distinct_stacks_and_return_monitor_stack(self):
        self.assertEqual(self.run_hook("_pkt_hookproc"),
                         (self.symbols["pkt_r0_stack_top"]-12,0,0,0,0))
        self.assertEqual(self.run_hook("timer_hook"),
                         (0,self.symbols["poll_r0_stack_top"]-12,
                          self.symbols["poll_r0_stack_top"]-8,1,0))
        self.assertEqual(self.run_hook("_irq11_hookproc"),(0,0,0,1,0))
        self.assertEqual(self.run_hook("_pkt_hookproc",owner=False),(0,0,0,1,0))
        self.assertEqual(self.run_hook("timer_hook",owner=False),(0,0,0,1,0))
        self.assertEqual(self.run_hook("_irq11_hookproc",owner=False),(0,0,0,1,0))
        self.assertEqual(self.run_hook("_pkt_hookproc",recursive=True),(0,0,0,0,1))
        self.assertEqual(self.run_hook("timer_hook",recursive=True),(0,0,0,1,0))
        self.assertEqual(self.run_hook("_irq11_hookproc",recursive=True),(0,0,0,1,0))


if __name__ == "__main__":
    unittest.main()
