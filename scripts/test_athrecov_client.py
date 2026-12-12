"""Exercise actual ATHRECOV.COM and its actual receive callback offline."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR, UC_HOOK_MEM_READ
from unicorn.x86_const import (
    UC_X86_REG_AX as AX, UC_X86_REG_BX as BX, UC_X86_REG_CX as CX,
    UC_X86_REG_DX as DX, UC_X86_REG_EAX as EAX, UC_X86_REG_ECX as ECX, UC_X86_REG_EDX as EDX,
    UC_X86_REG_CS as CS, UC_X86_REG_DS as DS, UC_X86_REG_ES as ES,
    UC_X86_REG_SS as SS, UC_X86_REG_SP as SP, UC_X86_REG_SI as SI,
    UC_X86_REG_DI as DI, UC_X86_REG_EFLAGS as FLAGS,
)

ROOT = Path(__file__).resolve().parents[1]
SEG = 0x2000
BASE = SEG << 4
DDB = 0x3000
VECTOR = 0x1234000d
COOKIE = 0x1234abcd87654321
STATION = bytes.fromhex("021346d7848a")
GATEWAY = bytes.fromhex("023344556677")
LOCAL = bytes([192, 0, 2, 10])
REMOTE = bytes([192, 0, 2, 1])
SEED = bytes(range(32))
KEY = b"testpassphrase"


class Foreground(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as d:
            program = Path(d, "ATHRECOV.COM")
            subprocess.run(["nasm", "-DRECOVERY_CLIENT=1", "-f", "bin", "-o", str(program),
                "crates/ferric-ath-provider/asm/athconn.asm"], cwd=ROOT, check=True)
            cls.image = program.read_bytes()
            auto = Path(d, "ATHAUTO.COM")
            subprocess.run(["nasm", "-DRECOVERY_CLIENT=1", "-DAUTO_RECOVERY_CLIENT=1", "-DATHAUTO_TEST_CLOCK=1", "-f", "bin",
                "-o", str(auto), "crates/ferric-ath-provider/asm/athconn.asm"], cwd=ROOT, check=True)
            cls.auto_image = auto.read_bytes()

    def run_client(self, *, refuse_release=False, new_generation=False, rejoin_status=0,
                   wrong_post_gateway=False, cancel=False, automatic=False, no_return=False,
                   precheck=None, captured_output=None, slow_clock=False, return_after=2,
                   file_mode=False, profile_mismatch=False, config=None):
        image = self.auto_image if automatic else self.image
        vm = Uc(UC_ARCH_X86, UC_MODE_16)
        vm.mem_map(0, 0x100000)
        vm.mem_write(BASE + 0x100, image)
        vm.mem_write(DDB << 4, b"\xcd\xfe\xcb")
        vm.mem_write(0x180, VECTOR.to_bytes(4, "little"))
        for reg in (CS, SS, DS, ES):
            vm.reg_write(reg, SEG)
        if file_mode:
            vm.mem_write(BASE + 0x80, b"\x03 /f")
        keys = iter((b"" if file_mode else b"TestAP\r6\r02060708090A\r" + KEY + b"\r")
                    + b"192.0.2.10\r192.0.2.1\r")
        opened = None
        console = iter(b"L\x1b" if cancel else b"LR")
        output = bytearray()
        events = []
        exits = []
        callback = None
        request = None
        phase = 0
        misses = 0
        return_queries = 0
        frame_counts = [0, 0, 0]
        cycles = 1 << 34
        reads = 0

        def flag(mask, on):
            vm.reg_write(FLAGS, (vm.reg_read(FLAGS) & ~mask) | (mask if on else 0))

        def call_receiver(packet):
            """Run both callback phases in the real COM, isolated like a far upcall."""
            cpu = Uc(UC_ARCH_X86, UC_MODE_16)
            cpu.mem_map(0, 0x100000)
            cpu.mem_write(BASE, bytes(vm.mem_read(BASE, 65536)))
            stop = 0xf000
            for sub in (0, 1):
                for reg in (CS, SS, DS, ES):
                    cpu.reg_write(reg, SEG)
                cpu.reg_write(SP, 0xff00)
                cpu.mem_write(BASE + 0xff00, stop.to_bytes(2, "little") + SEG.to_bytes(2, "little"))
                cpu.reg_write(AX, sub)
                cpu.reg_write(CX, len(packet))
                cpu.emu_start(BASE + callback, BASE + stop, count=1000)
                if sub == 0:
                    self.assertEqual(cpu.reg_read(ES), SEG)
                    dest = (cpu.reg_read(ES) << 4) + cpu.reg_read(DI)
                    self.assertGreater(dest, BASE + 0x100)
                    cpu.mem_write(dest, packet)
            vm.mem_write(BASE + 0x100, bytes(cpu.mem_read(BASE + 0x100, len(image))))

        def interrupt(_, no, _data):
            nonlocal callback, request, phase, misses, return_queries, cycles, opened
            tick = int.from_bytes(vm.mem_read(0x46c, 4), "little")
            if no != 0xfd:
                vm.mem_write(0x46c, (tick + 8).to_bytes(4, "little"))
            ax = vm.reg_read(AX)
            ah = ax >> 8
            flag(1, False)
            if no == 0x2f:
                self.assertEqual((ax, vm.reg_read(BX)), (0x1684, 0xfd0a))
                vm.reg_write(ES, DDB)
                vm.reg_write(DI, 0)
            elif no == 0xfd:
                self.assertTrue(automatic)
                cycles += {"clock-stalled": 750_000_000, "clock-backward-tsc": -1}.get(precheck, 1000)
                vm.reg_write(EAX, cycles & 0xffffffff)
                vm.reg_write(EDX, cycles >> 32)
            elif no == 0xfe:
                if ax == 0x0e:
                    ptr = (vm.reg_read(ES) << 4) + vm.reg_read(DI)
                    vm.mem_write(ptr+1, b"\x04")
                    vm.mem_write(ptr+34, b"\x01")
                    vm.mem_write(ptr+36, STATION)
                    vm.reg_write(AX, 0)
                    return
                self.assertEqual(ax, 0x2f)
                op = vm.reg_read(BX)
                if op in (0, 1, 2, 3):
                    if op == 3:
                        self.assertTrue(automatic)
                        if precheck != "no-beacon":
                            phase = 1
                    if op == 2:
                        self.assertTrue(automatic)
                        return_queries += 1
                        if not no_return and return_queries >= return_after:
                            phase = 2
                    cookie = COOKIE + (new_generation and phase == 2)
                    denied = (op == 3 and precheck == "no-beacon") or (op == 1 and misses < 3) or (op == 2 and (no_return or return_queries < return_after))
                    vm.reg_write(AX, 5 if denied else 0)
                    vm.reg_write(ECX, cookie & 0xffffffff)
                    vm.reg_write(EDX, cookie >> 32)
                elif op == 4:
                    self.assertTrue(automatic)
                    self.assertIsNone(callback)
                    ptr = (vm.reg_read(ES) << 4) + vm.reg_read(DI)
                    self.assertEqual(ptr, request)
                    data = bytes(vm.mem_read(ptr, 120))
                    self.assertEqual(data[112:120], COOKIE.to_bytes(8, "little"))
                    if file_mode:
                        self.assertEqual(data[3:10], bytes(7))
                    else:
                        self.assertEqual(data[3:10], bytes.fromhex("0602060708090a"))
                    if profile_mismatch:
                        vm.reg_write(AX, 6)
                    else:
                        self.assertEqual(data[0], 6)
                        self.assertEqual(data[16:22], b"TestAP")
                        vm.mem_write(ptr + 3, bytes.fromhex("0602060708090a"))
                        vm.reg_write(AX, 0)
                else:
                    self.assertEqual(op, 0x5257)
                    self.assertIsNone(callback)
                    ptr = (vm.reg_read(ES) << 4) + vm.reg_read(DI)
                    self.assertEqual(ptr, request)
                    data = bytes(vm.mem_read(ptr, 192))
                    self.assertEqual(data[48:48+len(KEY)], KEY)
                    self.assertEqual(data[112:120], COOKIE.to_bytes(8, "little"))
                    self.assertEqual(data[120], 0xa9 if automatic and no_return else 0)
                    self.assertEqual(data[160:192], SEED)
                    events.append("recover")
                    vm.mem_write(ptr, bytes(192))
                    vm.reg_write(EAX, rejoin_status)
            elif no == 0x60:
                if ax == 0x0201:
                    self.assertIsNone(callback)
                    ptr = (vm.reg_read(DS) << 4) + vm.reg_read(SI)
                    self.assertEqual(bytes(vm.mem_read(ptr, 2)), b"\x08\x06")
                    self.assertEqual(vm.reg_read(CX), 2)
                    self.assertEqual(vm.reg_read(ES), SEG)
                    callback = vm.reg_read(DI)
                    vm.reg_write(AX, 1)
                    events.append("claim")
                elif ax == 0x0300:
                    self.assertIsNotNone(callback)
                    self.assertEqual(vm.reg_read(BX), 1)
                    events.append("release")
                    if refuse_release:
                        flag(1, True)
                    else:
                        callback = None
                elif ax == 0x0400:
                    self.assertIsNotNone(callback)
                    self.assertLess(frame_counts[phase], 25)
                    self.assertEqual(vm.reg_read(CX), 60)
                    ptr = (vm.reg_read(DS) << 4) + vm.reg_read(SI)
                    data = bytes(vm.mem_read(ptr, 60))
                    self.assertEqual(data[:22], b"\xff"*6 + STATION + bytes.fromhex("08060001080006040001"))
                    self.assertEqual(data[22:42], STATION + LOCAL + b"\0"*6 + REMOTE)
                    frame_counts[phase] += 1
                    if phase == 0 and precheck == "send":
                        flag(1, True)
                    elif phase == 0 and precheck == "no-reply":
                        pass
                    elif phase == 1 and (automatic or frame_counts[1] > 1):
                        misses += 1
                        flag(1, True)
                    else:
                        gw = bytes.fromhex("0233445566ff") if phase == 2 and wrong_post_gateway else GATEWAY
                        call_receiver(STATION + gw + data[12:20] + b"\x00\x02" +
                            gw + REMOTE + STATION + LOCAL + b"\0"*18)
                else:
                    self.fail(f"unexpected packet-driver call {ax:04x}")
            elif no == 0x16:
                if ah == 1:
                    flag(0x40, automatic) # No operator key is ever available in automatic tests.
                else:
                    self.assertFalse(automatic)
                    self.assertEqual(ah, 0)
                    phase += 1
                    vm.reg_write(AX, next(console))
            elif no == 0x10:
                self.assertEqual(ah, 0x0e)
                output.append(ax & 255)
            elif no == 0x21:
                if ah not in (0x31, 0x4c):
                    self.assertIsNone(callback, "DOS call while callback remains live")
                if ah == 0x4a or ah == 0x3e:
                    pass
                elif ah == 0x3d:
                    ptr = (vm.reg_read(DS) << 4) + vm.reg_read(DX)
                    opened = bytes(vm.mem_read(ptr, 16)).split(b"\0", 1)[0]
                    self.assertIn(opened, (b"NONCE.BIN", b"WIFI.CFG"))
                    vm.reg_write(AX, 5)
                elif ah == 0x3f:
                    ptr = (vm.reg_read(DS) << 4) + vm.reg_read(DX)
                    if opened == b"NONCE.BIN":
                        request = ptr - 160
                        data = SEED
                    else:
                        self.assertTrue(file_mode)
                        data = config if config is not None else b"TestAP\r\n" + KEY + b"\r\n"
                    vm.mem_write(ptr, data)
                    vm.reg_write(AX, len(data))
                elif ah == 0x08:
                    vm.reg_write(AX, next(keys))
                elif ah == 0x35:
                    self.assertEqual(ax, 0x3560)
                    vm.reg_write(BX, VECTOR & 0xffff)
                    vm.reg_write(ES, VECTOR >> 16)
                elif ah in (0x09, 2):
                    if ah == 0x09:
                        ptr = (vm.reg_read(DS) << 4) + vm.reg_read(DX)
                        output.extend(bytes(vm.mem_read(ptr, 256)).split(b"$",1)[0])
                    else:
                        output.append(vm.reg_read(DX) & 255)
                elif ah in (0x31, 0x4c):
                    self.assertIsNotNone(request)
                    self.assertEqual(bytes(vm.mem_read(request, 193)), bytes(193))
                    exits.append((ah, ax & 255))
                    vm.emu_stop()
                else:
                    self.fail(f"unexpected DOS call {ax:04x}")
            else:
                self.fail(f"unexpected interrupt {no:02x}")

        def clock(_, _access, addr, size, _value, _data):
            nonlocal reads
            self.assertEqual((addr, size), (0x46c, 4))
            current = int.from_bytes(vm.mem_read(addr, 4), "little")
            reads += 1
            if precheck == "clock":
                advance = -1
            elif precheck == "clock-stalled":
                advance = 0
            elif slow_clock:
                advance = int(reads % 32 == 0)
            else:
                advance = 8
            vm.mem_write(addr, (current + advance).to_bytes(4, "little"))
        vm.hook_add(UC_HOOK_MEM_READ, clock, begin=0x46c, end=0x46f)
        vm.hook_add(UC_HOOK_INTR, interrupt)
        vm.emu_start(BASE + 0x100, BASE + 0x100 + len(image), count=150_000)
        self.assertEqual(len(exits), 1)
        self.assertNotIn(KEY, output)
        self.assertNotIn(SEED, output)
        if captured_output is not None:
            captured_output.extend(output)
        return exits[0], events, frame_counts

    def test_saved_profile_uses_config_and_live_channel_without_prompts(self):
        output = bytearray()
        result = self.run_client(automatic=True, file_mode=True, captured_output=output)
        self.assertEqual(result[0], (0x4c, 0))
        self.assertEqual(result[1], ["claim", "release", "recover", "claim", "release"])
        for label in (b"SSID (hidden input)", b"Channel 1-11", b"BSSID (12", b"passphrase (hidden)"):
            self.assertNotIn(label, output)

    def test_wrong_ssid_refuses_before_any_packet_driver_call(self):
        for file_mode in (False, True):
            with self.subTest(file_mode=file_mode):
                output = bytearray()
                result = self.run_client(automatic=True, file_mode=file_mode,
                                         profile_mismatch=True, captured_output=output)
                self.assertEqual(result[0], (0x4c, 5))
                self.assertEqual(result[1], [])
                self.assertIn(b"precheck=ssid-mismatch", output)
                self.assertNotIn(b"Watching this association", output)

    def test_bad_config_never_starts_recovery(self):
        output = bytearray()
        result = self.run_client(automatic=True, file_mode=True, config=b"TestAP\nshort",
                                 captured_output=output)
        self.assertEqual(result[0], (0x4c, 1))
        self.assertEqual(result[1], [])
        self.assertIn(b"Cannot read valid WIFI.CFG", output)

    def test_automatic_precheck_reports_distinct_failures_and_does_not_recover(self):
        for cause, label, sends in (
            ("send", b"arp-send-refused", 1),
            ("no-reply", b"no-matching-gateway-reply", 12),
            ("clock", b"clock-wait-failed", 1),
            ("clock-stalled", b"clock-wait-failed", 1),
            ("clock-backward-tsc", b"clock-wait-failed", 1),
            ("no-beacon", b"no-matching-current-ap-beacon", 1),
        ):
            with self.subTest(cause=cause):
                output = bytearray()
                result = self.run_client(automatic=True, precheck=cause, captured_output=output)
                self.assertEqual(result, ((0x4c,4),["claim","release"],[sends,0,0]))
                self.assertIn(b"ATHAUTO: precheck=" + label + b"\r\n", output)

    def test_automatic_waits_for_real_bios_progress_below_watchdog(self):
        output = bytearray()
        result = self.run_client(automatic=True, slow_clock=True, captured_output=output)
        self.assertEqual(result[0], (0x4c,0))
        self.assertIn("recover", result[1])
        self.assertNotIn(b"clock-wait-failed", output)

    def test_alternate_peer_is_reported_and_old_gateway_still_required(self):
        for wrong in (False, True):
            output = bytearray()
            result = self.run_client(automatic=True, rejoin_status=0xa8000000,
                                     wrong_post_gateway=wrong, captured_output=output)
            self.assertEqual(result[0], (0x4c, 4 if wrong else 0))
            self.assertEqual(result[1], ["claim","release","recover","claim","release"])
            self.assertIn(b"New AP authenticated.", output)
            self.assertEqual(b"Run DHCP before using network apps." in output, wrong)

    def test_checked_release_recover_reacquire_and_matching_gateway(self):
        self.assertEqual(self.run_client(), ((0x4c,0),["claim","release","recover","claim","release"],[1,4,1]))

    def test_failed_release_pins_without_recovery(self):
        self.assertEqual(self.run_client(refuse_release=True), ((0x31,7),["claim","release"],[1,4,0]))

    def test_stale_generation_and_cancel_never_recover(self):
        for kwargs, status in [({"new_generation":True},4),({"cancel":True},5)]:
            with self.subTest(**kwargs):
                self.assertEqual(self.run_client(**kwargs), ((0x4c,status),["claim","release"],[1,4,0]))

    def test_failed_rejoin_never_reacquires(self):
        self.assertEqual(self.run_client(rejoin_status=7), ((0x4c,7),["claim","release","recover"],[1,4,0]))

    def test_gateway_mac_is_checked_after_rejoin(self):
        self.assertEqual(self.run_client(wrong_post_gateway=True),
            ((0x4c,4),["claim","release","recover","claim","release"],[1,4,12]))

    def test_automatic_client_rejoins_without_operator_only_after_return(self):
        self.assertEqual(self.run_client(automatic=True), ((0x4c,0),
            ["claim","release","recover","claim","release"],[1,3,1]))

    def test_automatic_prints_both_sides_of_resident_call(self):
        for result in (0, 0xaa080005, 0xa9010007):
            with self.subTest(result=result):
                output = bytearray()
                self.run_client(automatic=True, rejoin_status=result, captured_output=output)
                enter = output.index(b"entering resident recovery")
                returned = output.index(b"resident recovery returned")
                self.assertLess(enter, returned)

    def test_automatic_client_keeps_status_5_and_prints_handoff_reason(self):
        for code, reason in [(1, b"packet-vector-changed"),
                             (5, b"association-or-arena-changed"),
                             (8, b"return-evidence-not-ready"),
                             (99, b"unclassified-refusal")]:
            with self.subTest(code=code):
                output = bytearray()
                result = self.run_client(automatic=True,
                                         rejoin_status=0xaa000005 | (code << 16),
                                         captured_output=output)
                self.assertEqual(result[0], (0x4c, 5))
                self.assertEqual(result[1], ["claim", "release", "recover"])
                self.assertIn(b"handoff=" + reason, output)

    def test_automatic_client_scans_once_after_no_same_channel_return(self):
        output = bytearray()
        self.assertEqual(self.run_client(automatic=True,no_return=True,
                                        rejoin_status=0xacf31107,captured_output=output),
            ((0x4c,7),["claim","release","recover"],[1,3,0]))
        self.assertIn(b"Trying one passive scan", output)
        self.assertIn(b"saved WPA2 network not confirmed", output)
        self.assertIn(b"scan rx=F ssid=3 channel-reject=1 eligible=1", output)

    def test_automatic_allows_late_original_channel_return_without_sweep(self):
        output = bytearray()
        result = self.run_client(automatic=True, return_after=50, captured_output=output)
        self.assertEqual(result[0], (0x4c, 0))
        self.assertNotIn(b"Trying one passive scan", output)


if __name__ == "__main__":
    unittest.main()
