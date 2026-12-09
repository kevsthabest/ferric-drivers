"""Offline DOS-client preflight tests (NASM and Python unicorn required)."""

from pathlib import Path
import subprocess
import tempfile
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR
from unicorn.x86_const import (
    UC_X86_REG_AX, UC_X86_REG_BX, UC_X86_REG_CS, UC_X86_REG_CX, UC_X86_REG_DI,
    UC_X86_REG_DS, UC_X86_REG_DX, UC_X86_REG_EFLAGS, UC_X86_REG_ES,
    UC_X86_REG_SS,
)

ROOT = Path(__file__).resolve().parents[1]


class ConnectPreflight(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as out:
            cls.binaries = {}
            for program in ("athconn", "athdisc", "athstate", "athmem", "athprobe"):
                binary = Path(out) / f"{program}.com"
                subprocess.run(
                    ["nasm", "-f", "bin", "-o", str(binary),
                     str(ROOT / f"crates/ferric-ath-provider/asm/{program}.asm")],
                    check=True,
                )
                cls.binaries[program] = binary.read_bytes()

    def run_client(self, *, policy=6, marker=0x5746, stage=4, supported=True,
                   resident=True, program="athconn", reconnect_status=None, reconnect_carry=False, probe_status=0, query_ok=True,
                   keys=b"TestAP\r6\r02060708090A\rtestpassphrase\r", capture=None):
        binary = self.binaries[program]
        program_segment, resident_segment = 0x2000, 0x3000
        vm = Uc(UC_ARCH_X86, UC_MODE_16)
        vm.mem_map(0, 0x100000)
        start = (program_segment << 4) + 0x100
        vm.mem_write(start, binary)
        vm.mem_write(resident_segment << 4, b"\xcd\xfe\xcb")  # mock far service
        vm.reg_write(UC_X86_REG_CS, program_segment)
        vm.reg_write(UC_X86_REG_SS, program_segment)
        calls, output, exit_codes = [], [], []
        keys = iter(keys)

        def carry(on):
            flags = vm.reg_read(UC_X86_REG_EFLAGS)
            vm.reg_write(UC_X86_REG_EFLAGS, (flags & ~1) | int(on))

        def interrupt(_, intno, _data):
            ax = vm.reg_read(UC_X86_REG_AX)
            ah = ax >> 8
            if intno == 0x2F:
                self.assertEqual(ax, 0x1684)
                self.assertEqual(vm.reg_read(UC_X86_REG_BX), 0xFD0A)
                vm.reg_write(UC_X86_REG_DI, 0)
                vm.reg_write(UC_X86_REG_ES, resident_segment if resident else 0)
            elif intno == 0xFE:
                calls.append(ax)
                if ax == 0x0E:
                    buf = (vm.reg_read(UC_X86_REG_ES) << 4) + vm.reg_read(UC_X86_REG_DI)
                    vm.mem_write(buf + 1, bytes([stage]))
                    vm.reg_write(UC_X86_REG_AX, 0)
                    carry(not query_ok)
                elif ax == 0 and program == "athprobe":
                    vm.reg_write(UC_X86_REG_AX, 1)
                    vm.reg_write(UC_X86_REG_BX, 0xFD0A)
                    carry(not supported)
                elif ax == 0x0A and program == "athprobe":
                    self.assertEqual(vm.reg_read(UC_X86_REG_BX), 0)
                    vm.reg_write(UC_X86_REG_AX, probe_status)
                    carry(False)
                elif ax == {"athconn": 0x26, "athdisc": 0x27, "athstate": 0x28, "athmem": 0x29}.get(program):
                    vm.reg_write(UC_X86_REG_AX, policy)
                    vm.reg_write(UC_X86_REG_BX, marker)
                    carry(not supported)
                elif ax == 0x25 and reconnect_status is not None:
                    self.assertEqual(vm.reg_read(UC_X86_REG_BX), 0xffff if policy==8 else 0)
                    if capture is not None:
                        buf = (vm.reg_read(UC_X86_REG_ES) << 4) + vm.reg_read(UC_X86_REG_DI)
                        capture.append(bytes(vm.mem_read(buf, 160)))
                    vm.reg_write(UC_X86_REG_AX, reconnect_status)
                    carry(reconnect_carry)
                else:
                    self.fail(f"unexpected resident call {ax:04x}")
            else:
                self.assertEqual(intno, 0x21)
                if ah == 0x4A and program == "athconn":
                    carry(False)  # DOS program-block resize, not a DMA allocation
                elif ah == 0x09:
                    ptr = (vm.reg_read(UC_X86_REG_DS) << 4) + vm.reg_read(UC_X86_REG_DX)
                    output.append(bytes(vm.mem_read(ptr, 256)).split(b"$", 1)[0])
                elif ah == 0x02:
                    output.append(bytes([vm.reg_read(UC_X86_REG_DX) & 0xFF]))
                elif ah == 0x3D and program == "athconn":
                    calls.append("open")
                    if reconnect_status is None:
                        carry(True)  # ordinary eligible path stops before input
                    else:
                        vm.reg_write(UC_X86_REG_AX, 5)
                        carry(False)
                elif ah == 0x3F and reconnect_status is not None:
                    ptr = (vm.reg_read(UC_X86_REG_DS) << 4) + vm.reg_read(UC_X86_REG_DX)
                    self.assertEqual(vm.reg_read(UC_X86_REG_CX), 33)
                    vm.mem_write(ptr, bytes(range(32)))
                    vm.reg_write(UC_X86_REG_AX, 32)
                    carry(False)
                elif ah == 0x3E and reconnect_status is not None:
                    carry(False)
                elif ah == 8 and reconnect_status is not None:
                    vm.reg_write(UC_X86_REG_AX, next(keys))
                elif ah == 0x4C:
                    exit_codes.append(ax & 0xFF)
                    vm.emu_stop()
                else:
                    self.fail(f"unexpected DOS call {ah:02x} (prompt or allocation)")
        vm.hook_add(UC_HOOK_INTR, interrupt)
        vm.emu_start(start, start + len(binary), count=10000)
        self.assertEqual(len(exit_codes), 1)
        return exit_codes[0], calls, b"".join(output)

    def test_closed_policy_refuses_before_nonce_and_credentials(self):
        status, calls, msg = self.run_client()
        self.assertEqual((status, calls), (6, [0x0E, 0x26]))
        self.assertIn(b"DMA is disabled", msg)

    def test_older_or_unrecognized_resident_refuses(self):
        for options in (dict(supported=False), dict(marker=0, policy=0),
                        dict(policy=2)):
            with self.subTest(options=options):
                status, calls, msg = self.run_client(**options)
                self.assertEqual((status, calls), (5, [0x0E, 0x26]))
                self.assertIn(b"Cannot verify", msg)

    def test_missing_or_unprobed_card_still_refuses_first(self):
        self.assertEqual(self.run_client(resident=False)[:2], (9, []))
        self.assertEqual(self.run_client(stage=2)[:2], (5, [0x0E]))

    def test_matching_eligible_policy_reaches_existing_nonce_step(self):
        self.assertEqual(self.run_client(policy=0)[:2], (1, [0x0E, 0x26, "open"]))


    def test_reconnect_uses_existing_arena_without_alloc_free_or_stay_resident(self):
        for status, carry, expected in ((0,False,0),(7,False,7),(0,True,7)):
            with self.subTest(status=status, carry=carry):
                code, calls, msg = self.run_client(policy=4, reconnect_status=status,
                                                   reconnect_carry=carry)
                self.assertEqual((code,calls), (expected,[0x0E,0x26,"open",0x25]))
                self.assertIn(f"ATHCONN: status={expected}".encode(), msg)

    def test_image_mode_neither_allocates_nor_stays_resident(self):
        for status, carry, expected in ((0,False,0),(7,False,7),(0,True,7)):
            with self.subTest(status=status, carry=carry):
                code,calls,msg=self.run_client(policy=8,reconnect_status=status,
                                               reconnect_carry=carry,
                                               keys=b"TestAP\rtestpassphrase\r")
                self.assertEqual((code,calls),(expected,[0x0E,0x26,"open",0x25]))
                self.assertIn(f"ATHCONN: status={expected}".encode(),msg)

    def test_image_mode_prompts_only_ssid_and_passphrase_and_sends_resolve_sentinel(self):
        capture=[]
        code,calls,msg=self.run_client(policy=8,reconnect_status=0,
                                       keys=b"TestAP\rtestpassphrase\r",
                                       capture=capture)
        self.assertEqual((code,calls),(0,[0x0E,0x26,"open",0x25]))
        (req,)=capture
        self.assertEqual(req[0],6)
        self.assertEqual(req[16:22],b"TestAP")
        self.assertEqual(req[1],14)
        self.assertEqual(req[48:62],b"testpassphrase")
        self.assertEqual(req[3],0)
        self.assertEqual(req[4:10],b"\0"*6)

    def test_image_mode_reports_scan_miss_with_its_own_message(self):
        code,calls,msg=self.run_client(policy=8,reconnect_status=4,
                                       keys=b"TestAP\rtestpassphrase\r")
        self.assertEqual((code,calls),(4,[0x0E,0x26,"open",0x25]))
        self.assertIn(b"No WPA2 AP with that SSID",msg)

    def test_reconnect_mode_still_prompts_for_channel_and_bssid(self):
        capture=[]
        code,calls,msg=self.run_client(policy=4,reconnect_status=0,capture=capture)
        self.assertEqual((code,calls),(0,[0x0E,0x26,"open",0x25]))
        (req,)=capture
        self.assertEqual(req[3],6)
        self.assertEqual(req[4:10],bytes([0x02,0x06,0x07,0x08,0x09,0x0A]))

    def test_logical_disconnect_does_not_fall_back_to_full_stop(self):
        for status in (0, 2, 7):
            with self.subTest(status=status):
                code, calls, msg = self.run_client(program="athdisc", policy=status, marker=0x5744)
                self.assertEqual((code, calls), (status, [0x27]))
                self.assertIn(f"ATHDISC: status={status}".encode(), msg)

    def test_logical_disconnect_rejects_old_or_unknown_resident(self):
        for options in (dict(marker=0), dict(supported=False), dict(policy=1)):
            values = {"policy": 0, "marker": 0x5744, **options}
            with self.subTest(options=options):
                self.assertEqual(self.run_client(program="athdisc", **values)[:2],
                                 (5, [0x27]))
        self.assertEqual(self.run_client(program="athdisc", resident=False)[:2], (9, []))


    def test_state_reports_phase_and_dma_gate_without_other_service_calls(self):
        for phase, label in enumerate((b"not probed", b"probed, no link", b"connected",
                                       b"disconnected, buffers retained",
                                       b"uncertain, do not unload")):
            for gate in (0, 0x100):
                with self.subTest(phase=phase, gate=gate):
                    code,calls,msg=self.run_client(program="athstate",policy=phase|gate,
                                                    marker=0x5753)
                    self.assertEqual((code,calls),(0,[0x28]))
                    self.assertIn(label,msg)
                    self.assertEqual(b"DMA blocked" in msg,bool(gate))

    def test_state_refuses_unknown_bits_codes_and_older_residents(self):
        for policy,marker,supported in ((5,0x5753,True),(0x202,0x5753,True),
                                        (0,0,True),(0,0x5753,False)):
            with self.subTest(policy=policy,marker=marker,supported=supported):
                self.assertEqual(self.run_client(program="athstate",policy=policy,
                    marker=marker,supported=supported)[:2],(5,[0x28]))
        self.assertEqual(self.run_client(program="athstate",resident=False)[:2],(9,[]))


    def test_arena_client_only_queries_own_resident(self):
        for code in range(6):
            with self.subTest(code=code):
                result,calls,msg=self.run_client(program="athmem",policy=code,marker=0x5741)
                self.assertEqual((result,calls),(code,[0x29]))
                self.assertIn(f"ATHMEM: arena check={code}".encode(),msg)
        self.assertEqual(self.run_client(program="athmem",policy=0,marker=0)[:2],
                         (6,[0x29]))
        self.assertEqual(self.run_client(program="athmem",resident=False)[:2],
                         (9,[]))


    def test_slot_zero_probe_leaves_successful_setup_active(self):
        code,calls,msg=self.run_client(program="athprobe")
        self.assertEqual((code,calls),(0,[0,0x0A,0x0E]))
        self.assertIn(b"ATHPROBE: status=0",msg)
        self.assertEqual(self.run_client(program="athprobe",probe_status=5)[:2],
                         (5,[0,0x0A]))
        self.assertEqual(self.run_client(program="athprobe",query_ok=False)[:2],
                         (7,[0,0x0A,0x0E]))
        self.assertEqual(self.run_client(program="athprobe",resident=False)[:2],(9,[]))

    def test_connect_names_which_gate_refused_without_opening_nonce(self):
        for options, label, calls in (
            (dict(stage=0), b"No active probe", [0x0E]),
            (dict(query_ok=False), b"Could not read probe state", [0x0E]),
            (dict(policy=5), b"resident refused this connection state", [0x0E,0x26]),
            (dict(marker=0), b"Cannot verify Wi-Fi DMA policy", [0x0E,0x26]),
        ):
            with self.subTest(options=options):
                code,seen,msg=self.run_client(**options)
                self.assertEqual((code,seen),(5,calls))
                self.assertIn(label,msg)


if __name__ == "__main__":
    unittest.main()
