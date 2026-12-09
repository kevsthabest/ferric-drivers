#!/usr/bin/env python3
"""Exercise standalone Ethernet without FERRIC.JLM on a disposable FAT12 image."""
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

def screen(sock, dest):
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
            s.settimeout(2)
            s.connect(str(sock))
            s.sendall(f'pmemsave 0xb8000 4000 "{dest}"\n'.encode())
            time.sleep(0.25)
            if dest.exists():
                raw = dest.read_bytes()
                return "\n".join(raw[i:i+160:2].decode("cp437", "replace").rstrip()
                                 for i in range(0, min(len(raw), 4000), 160))
    except OSError:
        pass
    return "(screen unavailable)"

def run(base, output, name, commands, nic, checks, plain=False):
    with tempfile.TemporaryDirectory(prefix="eth-qemu-") as work:
        work = Path(work)
        image, log, mon = work / "test.img", output / f"{name}.log", work / "mon.sock"
        shutil.copyfile(base, image)
        if plain:
            cfg = work / "CONFIG.SYS"
            cfg.write_bytes(b"FILES=20\r\nBUFFERS=10\r\nSHELL=COMMAND.COM /P\r\n")
            subprocess.run(["mcopy", "-o", "-i", str(image), str(cfg), "::/CONFIG.SYS"], check=True)
        bat = work / "AUTOEXEC.BAT"
        bat.write_bytes(("@ECHO OFF\r\n" + "\r\n".join(commands) +
                         "\r\nECHO ETHSMOKE-DONE > COM1\r\n").encode("ascii"))
        subprocess.run(["mcopy", "-o", "-i", str(image), str(bat), "::/AUTOEXEC.BAT"], check=True)
        args = ["qemu-system-i386", "-machine", "pc", "-cpu", "pentium3",
                "-accel", "tcg", "-m", "64", "-display", "none", "-no-reboot",
                "-serial", f"file:{log}", "-monitor", f"unix:{mon},server,nowait",
                "-drive", f"file={image},format=raw,if=floppy", "-boot", "a", "-nic", "none"]
        if nic:
            args += ["-netdev", "user,id=n0", "-device", "i82550,netdev=n0"]
        proc = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        text = ""
        try:
            deadline = time.monotonic() + 75
            while time.monotonic() < deadline and proc.poll() is None:
                if log.exists():
                    text = log.read_text(errors="replace")
                    if "ETHSMOKE-DONE" in text:
                        break
                time.sleep(0.25)
            dump = screen(mon, work / "screen.bin") if proc.poll() is None else "(QEMU exited)"
            (output / f"{name}-screen.txt").write_text(dump)
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
            stderr = proc.stderr.read().decode(errors="replace")
            if stderr:
                print(stderr)
        print(f"--- {name} serial ---\n{text}\n--- {name} screen ---\n{dump}")
        failures = [label for label, passed in checks(text) if not passed]
        if "ETHSMOKE-DONE" not in text:
            failures.append("DOS batch completed")
        if failures:
            raise SystemExit(f"{name}: FAIL: {', '.join(failures)}")
        print(f"{name}: PASS")

def main():
    base, output = map(Path, sys.argv[1:3])
    output = output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    if sys.argv[3:] in (["--packet-bench"], ["--packet-telemetry"], ["--reconnect"]):
        reconnect = sys.argv[3:] == ["--reconnect"]
        telemetry = reconnect or sys.argv[3:] == ["--packet-telemetry"]
        run(base, output, "packet-bench-no-card", [
            *(["ATHJOIN > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
               "ATHDISC > COM1", "IF ERRORLEVEL 10 GOTO BAD",
               "IF NOT ERRORLEVEL 9 GOTO BAD"] if reconnect else []),
            "ATHPKT > COM1",
            "IF ERRORLEVEL 10 GOTO BAD",
            "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD FRES.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD CARDBUS.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ATH5K.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "ATHPKT > COM1",
            "IF ERRORLEVEL 6 GOTO BAD",
            "IF NOT ERRORLEVEL 5 GOTO BAD",
            "ATHINIT > COM1",
            "IF ERRORLEVEL 6 GOTO BAD",
            "IF NOT ERRORLEVEL 5 GOTO BAD",
            "ATHPKT > COM1",
            "IF ERRORLEVEL 6 GOTO BAD",
            "IF NOT ERRORLEVEL 5 GOTO BAD",
            *(["ATHJOIN > COM1", "IF ERRORLEVEL 6 GOTO BAD", "IF NOT ERRORLEVEL 5 GOTO BAD",
               "ATHDISC > COM1", "IF ERRORLEVEL 6 GOTO BAD",
               "IF NOT ERRORLEVEL 5 GOTO BAD"] if reconnect else []),
            *(["ATHNET > COM1",
               "IF ERRORLEVEL 6 GOTO BAD",
               "IF NOT ERRORLEVEL 5 GOTO BAD"] if telemetry else []),
            "NTEST > COM1",
            "ECHO PACKET-REFUSALS-OK > COM1",
            "GOTO DONE",
            ":BAD",
            "ECHO PACKET-REFUSALS-BAD > COM1",
            ":DONE",
        ], False, lambda s: [
            ("missing resident refused", "ATHPKT: status=9" in s),
            ("unconnected install refuses and no owned vector", s.count("ATHPKT: status=5") == 2
             and "ATHINIT: status=5" in s),
            ("absence of packet-driver signature", "NTEST: found=0" in s),
            ("telemetry refuses without owner", not telemetry or
             ("ATHNET: status=5" in s and "rx-poll=" not in s)),
            ("disconnect requires resident and owned vector", not reconnect or
             ("ATHDISC: status=9" in s and "ATHDISC: status=5" in s)),
            ("rejoin refuses before credentials without a parked link", not reconnect or
             ("ATHJOIN: status=9" in s and "ATHJOIN: status=5" in s)),
            ("all exit codes matched", "PACKET-REFUSALS-OK" in s and "PACKET-REFUSALS-BAD" not in s),
        ])
        return
    if sys.argv[3:] == ["--prepare-only"]:
        run(base, output, "prepare-only", [
            "ATHPREP bogus > COM1",
            "IF ERRORLEVEL 2 GOTO BAD",
            "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ATHPREP > COM1",
            "IF ERRORLEVEL 10 GOTO BAD",
            "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD FRES.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD CARDBUS.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ATH5K.JLM > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            "ATHPREP > COM1",
            "IF ERRORLEVEL 3 GOTO BAD",
            "IF NOT ERRORLEVEL 2 GOTO BAD",
            "ATHCONN > COM1",
            "IF ERRORLEVEL 6 GOTO BAD",
            "IF NOT ERRORLEVEL 5 GOTO BAD",
            "ECHO PREP-REFUSALS-OK > COM1",
            "GOTO DONE",
            ":BAD",
            "ECHO PREP-REFUSALS-BAD > COM1",
            ":DONE",
        ], False, lambda s: [
            ("bad operands refused before dispatch", "ATHPREP: status=1" in s),
            ("missing resident refused", "ATHPREP: status=9" in s),
            ("real diagnostic resident refuses without card", "ATHPREP: status=2" in s),
            ("ordinary connect stays gated", "ATHCONN: status=5" in s and "WPA2 passphrase" not in s),
            ("all DOS exit codes matched", "PREP-REFUSALS-OK" in s and "PREP-REFUSALS-BAD" not in s),
        ])
        return
    if sys.argv[3:]:
        raise SystemExit("Unexpected QEMU mode")
    run(base, output, "fd01-preflight", [
        "FD01CHK > COM1",
        "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD FRES.JLM > COM1",
        "IF ERRORLEVEL 1 GOTO BAD",
        "FD01CHK > COM1",
        "IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD FERRIC.JLM > COM1",
        "IF ERRORLEVEL 1 GOTO BAD",
        "FD01CHK > COM1",
        "IF ERRORLEVEL 2 GOTO BAD",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "JLOAD CARDBUS.JLM > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "ECHO FD01-EXIT-CODES-PASS > COM1",
        "GOTO DONE",
        ":BAD",
        "ECHO FD01-EXIT-CODES-FAIL > COM1",
        ":DONE",
    ], False, lambda s: [
        ("core absent before JLOAD and with FRES alone", s.count("FD01CHK: resident=0") == 2),
        ("real integrated core detected", s.count("FD01CHK: resident=1") == 1),
        ("CardBus load guard", "'CARDBUS.JLM' failed to load." in s),
        ("probe exit codes", "FD01-EXIT-CODES-PASS" in s and "FD01-EXIT-CODES-FAIL" not in s),
    ])
    run(base, output, "ethernet", [
        "JLOAD FRES.JLM",
        "JLOAD I8255X.JLM",
        "ETHINIT > COM1",
        "NTEST > COM1",
        "JLOAD -u I8255X.JLM",
        "NTEST > COM1",
        "JLOAD -u FRES.JLM",
        "JLOAD FRES.JLM",
        "JLOAD I8255X.JLM",
        "ETHINIT > COM1",
        "NTEST > COM1",
        "JLOAD -u I8255X.JLM",
        "JLOAD -u FRES.JLM",
    ], True, lambda s: [
        ("two installs", s.count("ETHINIT: status=0") == 2),
        ("two real packet exchanges", s.count("NTEST: PASS") == 2),
        ("removed signature", "NTEST: found=0" in s),
        ("emulated MAC", s.count("NTEST: mac=52-54-00") == 2),
    ])
    run(base, output, "negative", [
        "JLOAD I8255X.JLM",
        "ETHINIT > COM1",
        "JLOAD FRES.JLM",
        "JLOAD I8255X.JLM",
        "ETHINIT > COM1",
        "JLOAD -u I8255X.JLM",
        "JLOAD -u FRES.JLM",
    ], False, lambda s: [
        ("missing dependency refused", "ETHINIT: status=9" in s),
        ("missing NIC handled", "ETHINIT: status=1" in s),
    ])

    run(base, output, "wireless-gates", [
        "CBSTART > COM1",
        "CBSTOP > COM1",
        "ATHDIAG > COM1",
        "JLOAD FRES.JLM",
        "JLOAD ATH5K.JLM",
        "ATHDIAG > COM1",
        "JLOAD CARDBUS.JLM",
        "CBSTART > COM1",
        "CBSTART /R > COM1",
        "CBSTART /r   > COM1",
        "CBSTART /RX > COM1",
        "CBSTOP > COM1",
        "JLOAD ATH5K.JLM",
        "ATHDIAG > COM1",
        "MMIOCTRL > COM1",
        "ATHINIT > COM1",
        "ATHSCAN > COM1",
        "ATHPROBE > COM1",
        "ATHCONN > COM1",
        "ATHSTATE > COM1",
        "ATHMEM > COM1",
        "ATHDISC > COM1",
        "ATHSTOP > COM1",
        "NTEST > COM1",
        "JLOAD -u ATH5K.JLM",
        "JLOAD -u CARDBUS.JLM",
        "JLOAD -u FRES.JLM",
        "ATHDIAG > COM1",
    ], False, lambda s: [
        ("missing dependencies refused and unload", s.count("ATHDIAG: resident=9") == 3),
        ("provider loads", s.count("ATHDIAG: resident=0") == 1),
        ("CardBus absent provider", "CBSTART: status=9" in s and "CBSTOP: status=9" in s),
        ("CardBus preflight and both recovery spellings refused without hardware", s.count("CBSTART: status=5") >= 3),
        ("CardBus malformed recovery option rejected", "CBSTART: status=1" in s),
        ("CardBus stop idempotent", "CBSTOP: status=0" in s),
        ("no bridge", "ATHDIAG: bridges=0" in s),
        ("no powered child", "ATHDIAG: probe=5" in s),
        ("no packet installation", "ATHDIAG: install=" not in s and "ATHINIT: status=5" in s),
        ("diagnostic ABI", "ATHDIAG: info_hex=" in s and "ATHDIAG: trace_hex=02000000" in s and "ATHDIAG: map_hex=0100000000000000FFFFFFFFFFFFFFFF" in s),
        ("positive control refuses non-target machine", "MMIOCTRL: record=0100000005000000" in s),
        ("scan refused without child", "ATHSCAN: status=5" in s),
        ("explicit probe refused without a CardBus child", "ATHPROBE: status=5" in s),
        ("connect refused before credentials", "ATHCONN: status=5" in s and
         "ATHCONN: No active probe." in s),
        ("state exposes blocked DMA with no card", "ATHSTATE: not probed; DMA blocked" in s),
        ("arena check reported a supported result", any(f"ATHMEM: arena check={code}" in s for code in range(6))),
        ("logical disconnect is a no-op without a link", "ATHDISC: status=0" in s),
        ("full shutdown succeeds", "ATHSTOP: status=0" in s),
        ("no public packet vector", "NTEST: found=0" in s),
        ("clean shutdown", "ATHDIAG: stop=0" in s),
    ])

    run(base, output, "wireless-batch", [
        "CALL WIFIGATE.BAT",
        "TYPE WIFIGATE.TXT > COM1",
        "TYPE CBPRE.TXT > COM1",
        "TYPE CBPOST.TXT > COM1",
        "NTEST > COM1",
    ], False, lambda s: [
        ("batch loaded resident once", s.count("ATHDIAG: resident=0") == 1),
        ("batch unloaded resident", s.count("ATHDIAG: resident=9") == 1),
        ("both PCI snapshots", s.count("CBPROBE: bridges=0") == 2),
        ("scan and install rejected", "ATHSCAN: status=5" in s and "ATHINIT: status=5" in s),
        ("no packet driver", "NTEST: found=0" in s),
        ("shutdown", "ATHSTOP: status=0" in s),
    ])

    run(base, output, "pci-evidence", [
        "PCIEVID > PCIEVID.TXT",
        "TYPE PCIEVID.TXT > COM1",
    ], False, lambda s: [
        ("inventory completed", "PCIEVID: END" in s),
        ("host bridge found", "PCI BDF=00:00.00" in s),
        ("config rows emitted", "00:" in s and "F0:" in s),
    ])

    run(base, output, "pnp-evidence-protected", [
        "PNPEVID > COM1",
    ], False, lambda s: [
        ("protected mode refuses call", "PNPEVID: END status=01" in s),
        ("no firmware query", "PNPEVID: fn0=" not in s),
    ])
    run(base, output, "pnp-evidence-wrong-bios", [
        "PNPEVID > COM1",
    ], False, lambda s: [
        ("different BIOS refuses call", "PNPEVID: END status=02" in s),
        ("no firmware query", "PNPEVID: fn0=" not in s),
    ], plain=True)

if __name__ == "__main__":
    main()
