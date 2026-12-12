"""Offline DOS-client preflight tests (NASM and Python unicorn required)."""

from pathlib import Path
import subprocess
import tempfile
import unittest

from unicorn import Uc, UC_ARCH_X86, UC_MODE_16, UC_HOOK_INTR
from unicorn.x86_const import (
    UC_X86_REG_AX, UC_X86_REG_EAX, UC_X86_REG_BX, UC_X86_REG_CS, UC_X86_REG_CX, UC_X86_REG_DI,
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

            diagnostic = Path(out) / "diagnostic.com"
            subprocess.run(["nasm", "-DCONNECT_RESULT=1", "-f", "bin", "-o", str(diagnostic),
                            str(ROOT / "crates/ferric-ath-provider/asm/athconn.asm")],check=True)
            cls.binaries["diagnostic"] = diagnostic.read_bytes()

            auto = Path(out) / "auto.com"
            subprocess.run(["nasm", "-DCONNECT_RESULT=1", "-DAUTO_BEACON=1", "-f", "bin",
                            "-o", str(auto), str(ROOT / "crates/ferric-ath-provider/asm/athconn.asm")],check=True)
            cls.binaries["auto"] = auto.read_bytes()
            auto_diag = Path(out) / "auto_diag.com"
            subprocess.run(["nasm", "-DCONNECT_RESULT=1", "-DAUTO_BEACON=1", "-DSTART_DETAIL=1",
                            "-f", "bin", "-o", str(auto_diag),
                            str(ROOT / "crates/ferric-ath-provider/asm/athconn.asm")], check=True)
            cls.binaries["auto_diag"] = auto_diag.read_bytes()
            join = Path(out) / "join.com"
            subprocess.run(["nasm", "-DREJOIN_ONLY=1", "-f", "bin", "-o", str(join),
                            str(ROOT / "crates/ferric-ath-provider/asm/athconn.asm")],check=True)
            cls.binaries["athjoin"] = join.read_bytes()

    def run_client(self, *, policy=6, marker=0x5746, stage=4, supported=True,
                   resident=True, program="athconn", reconnect_status=None, reconnect_carry=False, probe_status=0, query_ok=True,
                   diagnostic=False, response=b"", mac=b"\x00\x13\x46\xd7\x84\x8a", mac_ok=1,
                   input_keys=b"TestAP\r6\r02060708090A\rtestpassphrase\r", pre_connect=None,
                   auto=False, tail=b"", requests=None, credentials=None, file_error=None, start_detail=False):
        binary = self.binaries["auto_diag" if start_detail else "auto" if auto else "diagnostic" if diagnostic else program]
        program_segment, resident_segment = 0x2000, 0x3000
        vm = Uc(UC_ARCH_X86, UC_MODE_16)
        vm.mem_map(0, 0x100000)
        start = (program_segment << 4) + 0x100
        vm.mem_write(start, binary)
        vm.mem_write(start-0x80, bytes([len(tail)])+tail+b"\r")
        vm.mem_write(resident_segment << 4, b"\xcd\xfe\xcb")  # mock far service
        vm.reg_write(UC_X86_REG_CS, program_segment)
        vm.reg_write(UC_X86_REG_SS, program_segment)
        calls, output, exit_codes = [], [], []
        keys = iter(input_keys)
        credential_buffers = []
        request_ptr = None

        def carry(on):
            flags = vm.reg_read(UC_X86_REG_EFLAGS)
            vm.reg_write(UC_X86_REG_EFLAGS, (flags & ~1) | int(on))

        def interrupt(_, intno, _data):
            nonlocal request_ptr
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
                    vm.mem_write(buf + 34, bytes([mac_ok]))
                    vm.mem_write(buf + 36, mac)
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
                elif ax == {"athconn": 0x26, "athjoin": 0x26, "athdisc": 0x27, "athstate": 0x28, "athmem": 0x29}.get(program):
                    vm.reg_write(UC_X86_REG_AX, policy)
                    vm.reg_write(UC_X86_REG_BX, marker)
                    carry(not supported)
                elif ax == (0x2e if program == "athjoin" else 0x25) and reconnect_status is not None:
                    if pre_connect is not None:
                        pre_connect.append(b"".join(output))
                    self.assertEqual(vm.reg_read(UC_X86_REG_BX), 0xffff if policy==8 else 0)
                    ptr = (vm.reg_read(UC_X86_REG_ES) << 4) + vm.reg_read(UC_X86_REG_DI)
                    request_ptr = ptr
                    for scratch in credential_buffers:
                        self.assertEqual(bytes(vm.mem_read(scratch, 100)), bytes(100))
                    if requests is not None:
                        requests.append(bytes(vm.mem_read(ptr,192)))
                    if response:
                        vm.mem_write(ptr, response)
                    vm.reg_write(UC_X86_REG_EAX, reconnect_status)
                    carry(reconnect_carry)
                else:
                    self.fail(f"unexpected resident call {ax:04x}")
            else:
                self.assertEqual(intno, 0x21)
                if ah == 0x4A and program in ("athconn", "athjoin"):
                    carry(False)  # DOS program-block resize, not a DMA allocation
                elif ah == 0x09:
                    ptr = (vm.reg_read(UC_X86_REG_DS) << 4) + vm.reg_read(UC_X86_REG_DX)
                    output.append(bytes(vm.mem_read(ptr, 256)).split(b"$", 1)[0])
                elif ah == 0x02:
                    output.append(bytes([vm.reg_read(UC_X86_REG_DX) & 0xFF]))
                elif ah == 0x3D and program in ("athconn", "athjoin"):
                    ptr = (vm.reg_read(UC_X86_REG_DS) << 4) + vm.reg_read(UC_X86_REG_DX)
                    filename = bytes(vm.mem_read(ptr, 12)).split(b"\0", 1)[0]
                    if filename == b"WIFI.CFG":
                        calls.append("credentials")
                        self.assertEqual(ax, 0x3D00)
                        if credentials is None:
                            carry(True)
                        else:
                            vm.reg_write(UC_X86_REG_AX, 6)
                            carry(False)
                        return
                    self.assertEqual(filename, b"NONCE.BIN")
                    calls.append("open")
                    if reconnect_status is None:
                        carry(True)  # ordinary eligible path stops before input
                    else:
                        vm.reg_write(UC_X86_REG_AX, 5)
                        carry(False)
                elif ah == 0x3F and reconnect_status is not None:
                    ptr = (vm.reg_read(UC_X86_REG_DS) << 4) + vm.reg_read(UC_X86_REG_DX)
                    if vm.reg_read(UC_X86_REG_BX) == 6:
                        self.assertEqual(vm.reg_read(UC_X86_REG_CX), 100)
                        raw = credentials[:100]
                        vm.mem_write(ptr, raw)
                        credential_buffers.append(ptr)
                        vm.reg_write(UC_X86_REG_AX, len(raw))
                        carry(file_error == "read")
                        return
                    self.assertEqual(vm.reg_read(UC_X86_REG_CX), 33)
                    vm.mem_write(ptr, bytes(range(32)))
                    vm.reg_write(UC_X86_REG_AX, 32)
                    carry(False)
                elif ah == 0x3E and reconnect_status is not None:
                    carry(vm.reg_read(UC_X86_REG_BX) == 6 and file_error == "close")
                elif ah == 8 and reconnect_status is not None:
                    vm.reg_write(UC_X86_REG_AX, next(keys))
                elif ah == 0x4C:
                    for ptr in credential_buffers:
                        self.assertEqual(bytes(vm.mem_read(ptr, 100)), bytes(100))
                    if request_ptr is not None and credential_buffers:
                        self.assertEqual(bytes(vm.mem_read(request_ptr, 193)), bytes(193))
                    exit_codes.append(ax & 0xFF)
                    vm.emu_stop()
                else:
                    self.fail(f"unexpected DOS call {ah:02x} (prompt or allocation)")
        vm.hook_add(UC_HOOK_INTR, interrupt)
        vm.emu_start(start, start + len(binary), count=10000)
        self.assertEqual(len(exit_codes), 1)
        return exit_codes[0], calls, b"".join(output)

    def test_start_detail_is_bounded_and_preserves_retained_status(self):
        for check in range(1, 10):
            for tag, carry in ((0xd6, False), (0, False), (0xd6, True)):
                with self.subTest(check=check, tag=tag, carry=carry):
                    status, _, output = self.run_client(
                        policy=8, auto=True, start_detail=True, tail=b" /F",
                        reconnect_status=7, reconnect_carry=carry,
                        credentials=b"TestAP\nTestSecret", input_keys=b"",
                        response=bytes([1,0x4b,0x52,0xa7,check,0xd3,9,0,tag]),
                    )
                    self.assertEqual(status, 7)
                    self.assertNotIn(b"TestSecret", output)
                    if tag == 0xd6 and not carry:
                        self.assertIn(f"stage=start-retained start-check={check:02X}".encode(), output)
                        self.assertEqual(b" radio=09" in output, check == 3)
                    else:
                        self.assertNotIn(b"start-check=", output)

    def test_out_of_range_start_detail_is_not_displayed(self):
        status, _, output = self.run_client(
            policy=8, auto=True, start_detail=True, reconnect_status=7,
            input_keys=b"TestAP\rTestSecret\r",
            response=bytes([1,0x4b,0x52,0xa7,10,0xd3,9,0,0xd6]),
        )
        self.assertEqual(status, 7)
        self.assertIn(b"stage=start-retained", output)
        self.assertNotIn(b"start-check=", output)

    def test_saved_credentials_use_existing_auto_request(self):
        for ssid, secret, eol, ending in (
            (b"My Network", b" keep spaces ", b"\r\n", b"\r\n"),
            (b"A" * 32, b"b" * 63, b"\r\n", b"\r\n"),
            (b"DOS\x82", b"test$passphrase", b"\n", b""),
        ):
            with self.subTest(ssid=ssid):
                captured = []
                status, calls, output = self.run_client(
                    policy=8, auto=True, tail=b" /f", reconnect_status=0,
                    credentials=ssid + eol + secret + ending, input_keys=b"", requests=captured,
                )
                self.assertEqual((status, calls), (0, [0x0E, 0x26, "open", "credentials", 0x25]))
                req = captured[0]
                self.assertEqual(req[:2], bytes([len(ssid), len(secret)]))
                self.assertEqual(req[3:10], bytes(7))
                self.assertEqual(req[16:16+len(ssid)], ssid)
                self.assertEqual(req[48:48+len(secret)], secret)
                self.assertEqual(req[160:192], bytes(range(32)))
                self.assertNotIn(secret, output)
                self.assertNotIn(b"hidden", output)

    def test_bad_saved_credentials_never_call_connect_or_prompt(self):
        for raw, io_error in (
            (None, None), (b"", None), (b"AP", None), (b"\npassword", None),
            (b"AP\nshort", None), (b"A"*33+b"\npassword", None),
            (b"AP\n"+b"b"*64, None), (b"AP\npassword\nextra", None),
            (b"AP\rpassword", None), (b"AP\npass\0word", None),
            (b"AP\npass\xffword", None), (b"X"*100, None),
            (b"AP\npassword", "read"), (b"AP\npassword", "close"),
        ):
            with self.subTest(raw=raw, io_error=io_error):
                status, calls, output = self.run_client(
                    policy=8, auto=True, tail=b" /F", reconnect_status=0,
                    credentials=raw, input_keys=b"", file_error=io_error,
                )
                self.assertEqual((status, calls), (1, [0x0E, 0x26, "open", "credentials"]))
                self.assertIn(b"Cannot read valid WIFI.CFG", output)
                self.assertNotIn(b"password", output)

    def test_file_switch_respects_policy_and_cannot_combine_with_manual(self):
        for policy, tail, expected in ((6,b" /F",6), (4,b" /F",1), (8,b" /F /M",1)):
            with self.subTest(policy=policy, tail=tail):
                status, calls, _ = self.run_client(
                    policy=policy, auto=True, tail=tail, reconnect_status=0,
                    credentials=b"AP\npassword", input_keys=b"",
                )
                self.assertEqual((status, calls), (expected, [0x0E, 0x26]))

    def test_join_only_opens_seed_in_parked_mode(self):
        for policy in (0, 5, 6, 8):
            with self.subTest(policy=policy):
                status, calls, output = self.run_client(program="athjoin", policy=policy)
                self.assertEqual((status, calls), (5, [0x0e, 0x26]))
                self.assertIn(b"ATHJOIN: status=5", output)

    def test_join_uses_distinct_call_with_explicit_target(self):
        for result in (0, 2, 5, 7):
            with self.subTest(result=result):
                captured = []
                status, calls, output = self.run_client(program="athjoin", policy=4,
                    reconnect_status=result, requests=captured)
                self.assertEqual((status, calls), (result, [0x0e, 0x26, "open", 0x2e]))
                self.assertEqual(captured[0][3:10], bytes.fromhex("06 02 06 07 08 09 0a"))
                self.assertNotIn(b"testpassphrase", output)

    def test_join_decodes_only_supported_carry_clear_failure_tags(self):
        labels = ("retained-state", "endpoint", "tx-not-retired", "raw-rx-entry",
                  "80211-auth", "association", "wpa2-handshake", "session-transport",
                  "key-install", "raw-rx-restore", "connected-filter", "invalid-session-input")
        for code, label in enumerate(labels, start=1):
            with self.subTest(label=label):
                status, _, output = self.run_client(program="athjoin", policy=4,
                    reconnect_status=0xa7000007 | code << 16)
                self.assertEqual(status, 7)
                self.assertIn(f"ATHJOIN: status=7 stage=rejoin-retained detail={label}\r\n".encode(), output)
        for value, carry in ((7, False), (0xa7040007, True), (0xa70d0007, False),
                             (0xa7000007, False), (0xa6040007, False)):
            status, _, output = self.run_client(program="athjoin", policy=4,
                reconnect_status=value, reconnect_carry=carry)
            self.assertEqual(status, 7)
            self.assertIn(b"detail=unreported", output)
        status, _, output = self.run_client(program="athjoin", policy=4,
            reconnect_status=0xa7040000)
        self.assertEqual(status, 0)
        self.assertNotIn(b"detail=", output)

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
                                               reconnect_carry=carry)
                self.assertEqual((code,calls),(expected,[0x0E,0x26,"open",0x25]))
                self.assertIn(f"ATHCONN: status={expected}".encode(),msg)

    def test_diagnostic_result_names_retention_without_changing_exit_code(self):
        for reason, label in enumerate((b"start-retained", b"session-cleanup-retained",
                                        b"state-unavailable"), 1):
            with self.subTest(reason=reason):
                result,calls,msg=self.run_client(
                    diagnostic=True,policy=8,reconnect_status=7,response=bytes([reason,0x4b,0x52,0xa7]))
                self.assertEqual((result,calls),(7,[0x0E,0x26,"open",0x25]))
                self.assertIn(b"ATHCONN: status=7 stage="+label+(b" detail=unknown" if reason==2 else b"")+b"\r\n",msg)

    def test_session_detail_is_versioned_and_does_not_change_exit_status(self):
        labels = (b"session-input",b"pre-rx-stop",b"channel-tune",b"tx-setup",b"rx-start",
                  b"80211-auth",b"association",b"wpa2-handshake",b"key-install",
                  b"post-rx-transport",b"post-rx-link-input")
        for code, label in enumerate(labels,1):
            result,_,msg=self.run_client(diagnostic=True,policy=8,reconnect_status=7,
                                         response=bytes([2,0x4b,0x52,0xa7,code,0xd3]))
            self.assertEqual(result,7)
            self.assertIn(b"stage=session-cleanup-retained detail="+label+b"\r\n",msg)
        for code,tag in [(5,0),(12,0xd3),(0,0xd3)]:
            result,_,msg=self.run_client(diagnostic=True,policy=8,reconnect_status=7,
                                         response=bytes([2,0x4b,0x52,0xa7,code,tag]))
            self.assertEqual(result,7)
            self.assertIn(b"stage=session-cleanup-retained detail=unknown\r\n",msg)

    def test_auth_masks_are_diagnostic_only_and_versioned(self):
        for detail,tx,rx,tag,accepted in [(6,0x1a,7,0xd4,True),(6,0,0,0xd4,True),
                (7,8,0,0xd4,False),(6,0x40,0,0xd4,False),(6,8,8,0xd4,False),(6,8,0,0,False)]:
            result,_,msg=self.run_client(diagnostic=True,policy=8,reconnect_status=7,
                response=bytes([2,0x4b,0x52,0xa7,detail,0xd3,tx,rx,tag]))
            self.assertEqual(result,7)
            if accepted:
                self.assertIn(f" auth-tx={tx:02X} auth-rx={rx:02X}\r\n".encode(),msg)
            else:
                self.assertNotIn(b" auth-tx=",msg)

    def test_auth_status0_requires_matching_failed_completion_reply(self):
        for tx,tag,word,carry,expected in [
            (4,0xd5,0x12345678,False,b"12345678"),
            (4,0xd5,0,False,b"00000000"),
            (4,0,0x12345678,False,None),
            (2,0xd5,0x12345678,False,None),
            (4,0xd5,1,False,None),
            (4,0xd5,0xffffffff,False,None),
            (4,0xd5,0x12345678,True,None),
        ]:
            with self.subTest(tx=tx,tag=tag,word=word,carry=carry):
                _,_,msg=self.run_client(diagnostic=True,policy=8,reconnect_status=7,
                    reconnect_carry=carry,
                    response=bytes([2,0x4b,0x52,0xa7,6,0xd3,tx,0,0xd4,tag])+word.to_bytes(4,"little"))
                if expected is None:
                    self.assertNotIn(b"auth-s0=",msg)
                else:
                    self.assertIn(b"auth-s0="+expected+b"\r\n",msg)

    def test_diagnostic_result_never_interprets_missing_invalid_or_carry_reply(self):
        good=b"\x02KR\xa7"
        for response,carry in [(b"",False),(b"\x02KR\0",False),
                               (b"\x04KR\xa7",False),(good,True)]:
            with self.subTest(response=response,carry=carry):
                result,_,msg=self.run_client(diagnostic=True,policy=8,reconnect_status=7,
                                             response=response,reconnect_carry=carry)
                self.assertEqual(result,7)
                self.assertIn(b"ATHCONN: status=7 stage=unknown\r\n",msg)
        for diagnostic,policy,status in [(True,8,0),(False,8,7),(True,4,7)]:
            result,_,msg=self.run_client(diagnostic=diagnostic,policy=policy,
                                         reconnect_status=status,response=good)
            self.assertEqual(result,status)
            self.assertNotIn(b" stage=",msg)

    def test_diagnostic_prints_decoded_target_and_station_mac_before_connect(self):
        pre_connect = []
        result, calls, msg = self.run_client(
            diagnostic=True, policy=8, reconnect_status=7,
            mac=b"\x00\x13\x46\xd7\x84\x8a", mac_ok=1,
            input_keys=b"SecretSSID\r6\r02060708090a\rSuperSecretPass\r",
            pre_connect=pre_connect,
        )
        self.assertEqual((result, calls), (7, [0x0E, 0x26, "open", 0x25]))
        expected = b"ATHCONN: bssid=02:06:07:08:09:0A ch=6 sta=00:13:46:D7:84:8A\r\n"
        self.assertEqual(len(pre_connect), 1)
        self.assertIn(expected, pre_connect[0])
        self.assertNotIn(b"ATHCONN: status=", pre_connect[0])
        self.assertIn(expected, msg)
        self.assertNotIn(b"SecretSSID", msg)
        self.assertNotIn(b"SuperSecretPass", msg)

        pre_connect_11 = []
        _, _, msg11 = self.run_client(
            diagnostic=True, policy=8, reconnect_status=0,
            mac=b"\xaa\xbb\xcc\xdd\xee\xff", mac_ok=0,
            input_keys=b"TestAP\r11\r123456789ABC\rtestpassphrase\r",
            pre_connect=pre_connect_11,
        )
        expected11 = b"ATHCONN: bssid=12:34:56:78:9A:BC ch=11 sta=invalid\r\n"
        self.assertEqual(len(pre_connect_11), 1)
        self.assertIn(expected11, pre_connect_11[0])
        self.assertIn(expected11, msg11)

        for diagnostic, policy in [(False, 8), (True, 4)]:
            _, _, other = self.run_client(diagnostic=diagnostic, policy=policy, reconnect_status=0)
            self.assertNotIn(b"ATHCONN: bssid=", other)

    def test_auto_uses_two_prompts_and_reports_resolved_address_only(self):
        req=[]
        bssid=bytes.fromhex("0c ac 8a 8a e0 af")
        response=bytes(14)+b"\xb1\x01"+bssid
        code,calls,msg=self.run_client(auto=True,policy=8,reconnect_status=0,requests=req,
            input_keys=b"PrivateSSID\rSecretPassphrase\r",response=response)
        self.assertEqual((code,calls),(0,[0x0E,0x26,"open",0x25]))
        self.assertEqual(req[0][:10],bytes([11,16])+bytes(8))
        self.assertEqual(req[0][16:27],b"PrivateSSID")
        self.assertEqual(req[0][48:64],b"SecretPassphrase")
        self.assertIn(b"bssid=0C:AC:8A:8A:E0:AF ch=1 sta=00:13:46:D7:84:8A",msg)
        for text in (b"PrivateSSID",b"SecretPassphrase",b"Channel",b"BSSID"):
            self.assertNotIn(text,msg)

    def test_auto_manual_override_keeps_bssid_and_channel_input(self):
        req=[]
        code,calls,msg=self.run_client(auto=True,policy=8,reconnect_status=0,
            tail=b" /m ",requests=req)
        self.assertEqual((code,calls),(0,[0x0E,0x26,"open",0x25]))
        self.assertEqual(req[0][3:10],bytes([6,2,6,7,8,9,10]))
        self.assertIn(b"bssid=02:06:07:08:09:0A ch=6",msg)
        self.assertNotIn(b"selecting AP",msg)

    def test_scan_refusals_retain_and_never_report_prereply_garbage(self):
        for reason,out in [(4,b"no-matching-wpa2-ap-retained"),(5,b"scan-incomplete-retained")]:
            code,_,msg=self.run_client(auto=True,policy=8,reconnect_status=7,
                input_keys=b"TestAP\rtestpassphrase\r",response=bytes([reason])+b"KR\xa7")
            self.assertEqual(code,7)
            self.assertIn(b"ATHCONN: status=7 stage="+out,msg)
            self.assertNotIn(b"bssid=",msg)
        code,calls,_=self.run_client(auto=True,policy=8,tail=b" /MM",reconnect_status=0)
        self.assertEqual((code,calls),(1,[0x0E,0x26]))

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
