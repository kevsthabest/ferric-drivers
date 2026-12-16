#!/usr/bin/env python3
"""Read-only ALIAUD V86 smoke in an isolated FreeDOS/Jemm floppy."""
from pathlib import Path
import argparse
import re
import hashlib
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
COMMANDS = [
    "ALIINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    "JLOAD ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ALIINFO > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
    "ALIINFO /G > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ALIINFO /P > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
    "ALIINFO /S > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
    "JLOAD -u ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ALIINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "JLOAD ALIAUD.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
    "ALIINFO > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO END",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":END", "ECHO ALIAUD-SMOKE-DONE > COM1",
]



def soundfont_fixture(zones=1, presets=1):
    """Self-authored looped triangle; optionally reuse it in many regions."""
    import struct

    def rec(fmt, *values):
        return struct.pack("<" + fmt, *values)

    def chunk(tag, data):
        return tag + rec("I", len(data)) + data + (b"\0" if len(data) & 1 else b"")

    def group(tag, *parts):
        return chunk(b"LIST", tag + b"".join(parts))

    def preset(name, bag, program=0):
        return rec("20sHHHIII", name, program, 0, bag, 0, 0, 0)

    def sample(name, start, end, loop_start, loop_end):
        return rec("20sIIIIIBbHH", name, start, end, loop_start, loop_end, 22050, 60, 0, 0, 1)

    wave = b"".join(rec("h", (16 - abs((i % 64) - 32)) * 850) for i in range(512))
    sdta = group(b"sdta", chunk(b"smpl", wave + b"\0" * 92))
    info = group(b"INFO", chunk(b"ifil", rec("HH", 2, 1)), chunk(b"isng", b"EMU8000\0"),
                 chunk(b"INAM", b"Ferric QEMU tone\0"))
    # Assign disjoint notes for valid multi-region banks. Keep the original
    # single-region fixture byte-for-byte identical.
    if zones == 1:
        instrument_gens = rec("HHHH", 54, 1, 53, 0)
        stride = 2
    else:
        instrument_gens = b"".join(
            rec("HHHHHH", 43, (i % 128) * 257, 54, 1, 53, 0) for i in range(zones)
        )
        stride = 3
    pdta = group(
        b"pdta",
        chunk(b"phdr", b"".join(preset(b"Ferric test", i, i) for i in range(presets)) + preset(b"EOP", presets)),
        chunk(b"pbag", b"".join(rec("HH", i, 0) for i in range(presets + 1))),
        chunk(b"pmod", bytes(10)),
        chunk(b"pgen", rec("HH", 41, 0) * presets + rec("HH", 60, 0)),
        chunk(b"inst", rec("20sH20sH", b"Triangle", 0, b"EOI", zones)),
        chunk(b"ibag", b"".join(rec("HH", i * stride, 0) for i in range(zones + 1))),
        chunk(b"imod", bytes(10)),
        chunk(b"igen", instrument_gens + rec("HH", 60, 0)),
        chunk(b"shdr", sample(b"Triangle", 0, 512, 64, 448) + sample(b"EOS", 512, 512, 512, 512)),
    )
    return chunk(b"RIFF", b"sfbk" + info + sdta + pdta)


def run(base, files, commands, fixtures=(), memory_mib=64):
    with tempfile.TemporaryDirectory(prefix="aliaud-qemu-") as temp:
        temp = Path(temp)
        image, log, batch = (temp / name for name in ("audio.img", "qemu.log", "AUTOEXEC.BAT"))
        shutil.copyfile(base, image)
        batch.write_bytes(("\r\n".join(["@ECHO OFF", *commands, ""])).encode("ascii"))
        # Pass both host paths and explicit DOS destinations to mcopy; no need
        # for the supplied fixture's host file name to match its DOS name.
        extras = []
        for name, blob in fixtures:
            fixture = temp / name
            fixture.write_bytes(blob)
            extras.append((fixture, name))
        for path, name in [(batch, "AUTOEXEC.BAT"), *files, *extras]:
            subprocess.run(["mcopy", "-o", "-i", str(image), str(path), "::/" + name], check=True)
        proc = subprocess.Popen([
            "qemu-system-i386", "-machine", "pc", "-cpu", "pentium3", "-accel", "tcg",
            "-m", str(memory_mib), "-display", "none", "-no-reboot", "-monitor", "none", "-nic", "none",
            "-drive", f"file={image},format=raw,if=floppy", "-boot", "a",
            "-serial", f"file:{log}",
        ], stdin=subprocess.DEVNULL)
        serial = ""
        try:
            deadline = time.monotonic() + 70
            while time.monotonic() < deadline:
                if log.exists():
                    serial = log.read_text(errors="replace")
                if "ALIAUD-SMOKE-DONE" in serial or proc.poll() is not None:
                    break
                time.sleep(0.2)
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
        print(serial)
        if ("ALIAUD-SMOKE-PASS" not in serial or "ALIAUD-SMOKE-DONE" not in serial
                or "ALIAUD-SMOKE-FAIL" in serial):
            raise SystemExit("ALIAUD smoke failed")
        return serial


def pinned(path, expected):
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
        raise SystemExit(f"{path.name} does not match the pinned fixture hash")
    return path


def pair_host():
    """Use the exact VSBTEST HDPMI 3.24 host, independently of the older smoke fixture."""
    import io
    import zipfile
    expected = "5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058"
    url = "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip"
    blob = subprocess.check_output(["curl", "--proto", "=https", "-fsSL",
                                    "--max-time", "45", "--retry", "2", url])
    with zipfile.ZipFile(io.BytesIO(blob)) as archive:
        data = archive.read("BIN/HDPMI32i.EXE")
    if hashlib.sha256(data).hexdigest() != expected:
        raise SystemExit("VSBTEST HDPMI fixture mismatch")
    print("ALIPAIR host", expected, flush=True)
    return ("HDPMI32I.EXE", data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path, help="scratch FreeDOS/Jemm boot floppy")
    parser.add_argument("integrated", type=Path, help="FERRIC.JLM fixture")
    parser.add_argument("--vsbhda-dir", type=Path, help="opt-in build drop with ALIPREV.DRV")
    parser.add_argument("--hdpmi", type=Path, help="pinned HDPMI32I.EXE")
    parser.add_argument("--review-fres", type=Path, help="run ALIASET refusals with pinned FD0B FRES.JLM")
    parser.add_argument("--review-fres-sha256",
                        help="override the legacy binary pin for a verified source build")
    parser.add_argument("--rehearse", action="store_true", help="test the ALISIM Jemm fixture")
    parser.add_argument("--model-vsbhda-dir", type=Path,
                        help="exercise ALIMODEL.DRV through the real VSBHDA loader")
    parser.add_argument("--require-standalone-refusal", action="store_true",
                        help="require the ALISTAND refusal driver in the model build drop")
    parser.add_argument("--require-loader-guard", action="store_true",
                        help="execute the loader's synthetic guard cases in DOS")
    parser.add_argument("--require-route-evidence", action="store_true",
                        help="verify the separate ALIEVID observation-only provider")
    args = parser.parse_args()
    if args.require_loader_guard and not args.require_standalone_refusal:
        parser.error("--require-loader-guard requires the ALISTAND lab build")
    if args.require_standalone_refusal and (
            not args.model_vsbhda_dir or not (args.model_vsbhda_dir / "ALISTAND.DRV").is_file()):
        parser.error("ALISTAND.DRV required for the standalone refusal leg")
    if args.review_fres_sha256 is not None and (
            not args.review_fres or not re.fullmatch(r"[0-9a-f]{64}", args.review_fres_sha256)):
        parser.error("--review-fres-sha256 requires --review-fres and a lowercase SHA-256")
    if bool(args.vsbhda_dir or args.model_vsbhda_dir) != bool(args.hdpmi):
        parser.error("a VSBHDA build drop and --hdpmi must be supplied together")
    common = [(ROOT / "out/ALIAUD.JLM", "ALIAUD.JLM"),
              (ROOT / "out/ALIINFO.COM", "ALIINFO.COM")]
    serial = run(args.base, [*common, (args.integrated, "FERRIC.JLM")], COMMANDS)
    statuses = [line.strip() for line in serial.splitlines() if line.startswith("ALIINFO: status=")]
    expected = ["ALIINFO: status=" + str(code) for code in (9, 1, 4, 4, 9, 9)]
    if (statuses != expected
            or "ALIINFO: inventory only; no setup or playback lease" not in serial):
        raise SystemExit("ALIAUD real-mode ABI mismatch")

    if args.review_fres:
        fres = pinned(args.review_fres, args.review_fres_sha256 or
                      "783ef9be51bc4ffbc07ee4046504dfdcc9ca2ab8fbd6480f015126dc1a1b07d9")
        commands = [
            "JLOAD ALIASET.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /G > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /C > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /E > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /N > COM1", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /N > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /N > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "ALISCHK /C > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "ALISCHK /E > COM1", "IF ERRORLEVEL 4 GOTO BAD", "IF NOT ERRORLEVEL 3 GOTO BAD",
            "JLOAD -u ALIASET.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u FRES.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            *COMMANDS[-6:],
        ]
        serial = run(args.base, [
            (ROOT / "out/ALIASET.JLM", "ALIASET.JLM"), (ROOT / "out/ALISCHK.COM", "ALISCHK.COM"),
            (fres, "FRES.JLM"), (args.integrated, "FERRIC.JLM"),
        ], commands)
        statuses = [line.strip() for line in serial.splitlines() if line.startswith("ALISCHK: status=")]
        if ("ALISCHK: BAR0=" in serial or
                statuses != ["ALISCHK: status=" + str(code) for code in (1, 1, 4, 1, 3, 3, 3)]):
            raise SystemExit("ALIASET refusal ABI mismatch")

    if args.rehearse:
        commands = [
            "ALISIMT", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISIMT", "IF ERRORLEVEL 5 GOTO BAD", "IF NOT ERRORLEVEL 4 GOTO BAD",
            "JLOAD -u ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ALISIM.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISIMT", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISIMT", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u ALISIM.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISIMT", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD FERRIC.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ALISIM.JLM > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ALISIMT", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "ECHO ALISIM-REHEARSAL-PASS > COM1",
            *COMMANDS[-6:],
        ]
        serial = run(args.base, [
            *common, (args.integrated, "FERRIC.JLM"),
            (ROOT / "out/ALISIM.JLM", "ALISIM.JLM"),
            (ROOT / "out/ALISIMT.COM", "ALISIMT.COM"),
        ], commands)
        if "ALISIM-REHEARSAL-PASS" not in serial:
            raise SystemExit("ALISIM rehearsal missing")

    if args.model_vsbhda_dir:
        drop = args.model_vsbhda_dir
        qpiemu = pinned(drop / "QPIEMU.DLL",
                        "005ed2b78820043cbc740e655c4821a9c9bfd8695391a7a05a8ae8799727de26")
        hdpmi = pinned(args.hdpmi,
                       "f6913b490ef30b709d94323889e2f857aa0d1bee0638e09ba6d9a917d3cb34e8")
        vsb = "VSBHDA /DF:ALIMODEL.DRV /B2 > COM1"
        commands = [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1", vsb,
            "JLOAD ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb,
            "JLOAD -u ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ALIASET.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb,
            "JLOAD -u ALIASET.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ALISIM.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb, vsb,
            "JLOAD -u ALISIM.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb,
            *COMMANDS[-6:],
        ]
        serial = run(args.base, [
            (ROOT / "out/ALIAUD.JLM", "ALIAUD.JLM"), (ROOT / "out/ALIASET.JLM", "ALIASET.JLM"),
            (ROOT / "out/ALISIM.JLM", "ALISIM.JLM"), (qpiemu, "QPIEMU.DLL"), (hdpmi, "HDPMI32I.EXE"),
            (drop / "ALIMODEL.DRV", "ALIMODEL.DRV"), (drop / "VSBHDA.EXE", "VSBHDA.EXE"),
        ], commands)
        reports = [line.strip() for line in serial.splitlines() if line.startswith("ALIMODEL:")]
        missing = "ALIMODEL: standalone provider not found"
        refused = "ALIMODEL: model ABI not accepted"
        model = "ALIMODEL: cold model checked; no playback lease"
        if (reports != [missing, refused, refused, model, model, missing]
                or serial.count("Error: VSBHDA not installed.") != 6):
            raise SystemExit("ALIMODEL VSBHDA ABI or no-card invariant failed")

    if args.model_vsbhda_dir and (args.model_vsbhda_dir / "ALISTAND.DRV").is_file():
        vsb = "VSBHDA /DF:ALISTAND.DRV /B2 > COM1"
        guard = ["VSBHDA /FGTEST > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if args.require_loader_guard else []
        xms = ["VSBHDA /FXMSTEST > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if args.require_loader_guard else []
        midi = [
            "VSBHDA /FSFTEST:FXTONE.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FMIX16:FXTONE.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FMIX64:FXTONE.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FASFCHECK:FXTONE.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALIBANK 2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD", "IF ERRORLEVEL 2 GOTO BAD",
            "VSBHDA /FLIVECHECK:FXTONE.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FLOAD:FXTONE.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",

            "VSBHDA /FASFCHECK:MISSING.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FASFCHECK:FXBAD.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FSFTEST:MISSING.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "VSBHDA /FSFTEST:FXBAD.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
        ] if args.require_loader_guard else []
        sf_files = (("FXTONE.SF2", soundfont_fixture()), ("FXBAD.SF2", b"not a SoundFont")) if midi else ()
        commands = [
            *guard,
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1", *xms, *midi, vsb,
            "JLOAD ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb,
            "JLOAD -u ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD ALIASET.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb, vsb,
            *(["VSBHDA /FALINATIVE /FALITRACE /B2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
               "ALITRACE > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD", "IF ERRORLEVEL 2 GOTO BAD"]
              if args.require_loader_guard else []),
            "JLOAD -u ALIASET.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD", vsb,
            *COMMANDS[-6:],
        ]
        if args.require_loader_guard:
            # Fresh 256 MiB boot, no FRES/ALIASET/audio device. Keep the PCM
            # window and both 24 MiB XMS locks alive in one HDPMI client.
            host = pair_host()
            pair = run(args.base, [
                (qpiemu, "QPIEMU.DLL"),
                (drop / "VSBHDA.EXE", "VSBHDA.EXE"),
            ], [
                "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "HDPMI32I -r > COM1",
                "VSBHDA /FLIVEPAIR:G4096.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                *COMMANDS[-6:],
            ], fixtures=[("G4096.SF2", soundfont_fixture(128, 32)), host], memory_mib=256)
            expected = [
                "slot=0 map-enter", "slot=0 map-return",
                "slot=1 load-enter", "slot=1 map-enter", "slot=1 map-return", "slot=1 load-return",
                "slot=2 map-enter", "slot=2 map-return",
                "slot=1 read-enter", "slot=1 read-return",
                "slot=2 read-enter", "slot=2 read-return",
                "two-window startup PASS",
            ]
            markers = [line.strip()[len("ALIPAIR: "):]
                       for line in pair.splitlines() if line.startswith("ALIPAIR: ")]
            if markers != expected:
                raise SystemExit("4096-region two-window HDPMI startup trace mismatch")

            # Keep negative controls separate from the resident test.
            rejects = run(args.base, [
                (qpiemu, "QPIEMU.DLL"), (drop / "VSBHDA.EXE", "VSBHDA.EXE"),
            ], [
                "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "HDPMI32I -r > COM1",
                "VSBHDA /FASFCHECK:G4224.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                "VSBHDA /FASFCHECK:P129.SF2 > COM1", "IF NOT ERRORLEVEL 1 GOTO BAD",
                *COMMANDS[-6:],
            ], fixtures=[("G4224.SF2", soundfont_fixture(128, 33)),
                         ("P129.SF2", soundfont_fixture(129)), host], memory_mib=256)
            if rejects.count("ALISF: direct load refused") != 2:
                raise SystemExit("Bank or preset region limit negative control failed")

            # Separate disposable boot. Exit through MAIN.C's real TSR tail
            # with both XMS locks held, then enter HDPMI from another client.
            resident = run(args.base, [
                (qpiemu, "QPIEMU.DLL"), (drop / "PAIRTSR.EXE", "PAIRTSR.EXE"),
            ], [
                "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                # HDPMI -r can set a nonzero exit status on successful residency.
                "HDPMI32I -r > COM1",
                "PAIRTSR /FPAIRTSR32:FXTONE.SF2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "PAIRTSR /FXMSTEST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                *COMMANDS[-6:],
            ], fixtures=[*sf_files[:1], host], memory_mib=256)
            if ("HDPMI32 now resident" not in resident or
                    "ALIPAIR: slot=0 tsr-enter" not in resident or
                    "FERRIC-XMS-RING-PASS" not in resident):
                raise SystemExit("Live TSR or second HDPMI client failed")


        serial = run(args.base, [
            (ROOT / "out/ALIAUD.JLM", "ALIAUD.JLM"), (ROOT / "out/ALIASET.JLM", "ALIASET.JLM"),
            (qpiemu, "QPIEMU.DLL"), (hdpmi, "HDPMI32I.EXE"),
            (drop / "ALISTAND.DRV", "ALISTAND.DRV"), (drop / "VSBHDA.EXE", "VSBHDA.EXE"),
            *([(drop / "ALITRACE.COM", "ALITRACE.COM"), (drop / "ALIBANK.COM", "ALIBANK.COM")]
              if args.require_loader_guard else []),
        ], commands, fixtures=sf_files)
        if args.require_loader_guard:
            if serial.count("ALITRACE: no report at 220h") != 1 or "ALITRACE v1:" in serial:
                raise SystemExit("ALITRACE did not refuse when native hardware was absent")
            if serial.count("FERRIC-LOADER-GUARD-PASS") != 1:
                raise SystemExit("VSBHDA loader guard did not run exactly once")
            if serial.count("FERRIC-XMS-RING-PASS") != 1 or "FERRIC-XMS-RING-REFUSED" in serial:
                raise SystemExit("VSBHDA checked XMS ring probe failed")
            if serial.count("FERRIC-SF-RENDER-PASS") != 1 or serial.count("FERRIC-SF-REFUSED 1") != 2:
                raise SystemExit("VSBHDA SoundFont synthesis or negative controls failed")
            if serial.count("ALISF: paired direct load PASS") != 1 or serial.count("ALISF: direct load refused") != 2:
                raise SystemExit("Direct hardware SoundFont XMS load or negative controls failed")
            if serial.count("ALIBANK: no paired bank at 220h") != 1 or "ALIBANK: active slot" in serial:
                raise SystemExit("ALIBANK did not refuse with no paired hardware driver")
            if serial.count("ALIFONT: XMS copy PASS") != 1 or serial.count("ALIFONT: start the matching VSBHDA with /FALIVE first") != 1:
                raise SystemExit("Foreground SoundFont transfer or no-driver refusal failed")

            for cap in (16, 64):
                marker = f"ALIMIXBENCH: cap={cap} peak={cap} min={cap} pcm_blocks=128 frames=65536 rate=48000"
                if serial.count(marker) != 1:
                    raise SystemExit(f"VSBHDA timed mixer workload did not sustain {cap} voices")
            timings = re.findall(r"^ALIMIXTIME: ticks=(\d+) max16_ticks=(\d+) tick_hz=(\d+)\s*$",
                                 serial, re.MULTILINE)
            if len(timings) != 2 or any(int(hz) != 1000 or not 0 <= int(peak) <= int(total)
                                         for total, peak, hz in timings):
                raise SystemExit("VSBHDA mixer timing fields malformed")
        reports = [line.strip() for line in serial.splitlines() if line.startswith("ALISTAND:")]
        missing = "ALISTAND: ALIASET.JLM (FD0D) not loaded"
        legacy = "ALISTAND: provider ABI mismatch"
        held = "ALISTAND: playback held; no card installed"
        routes = [line.strip() for line in serial.splitlines() if line.startswith("ALIROUTE:")]
        if routes != ["ALIROUTE: no prepared codec route"] * 2:
            raise SystemExit("ALISTAND scalar route refusal did not match")
        preflights = [line.strip() for line in serial.splitlines() if line.startswith("ALIPREF:")]
        if preflights != ["ALIPREF: reservation refused status=1"] * 2:
            raise SystemExit("ALISTAND owned preflight did not refuse absent ALi hardware")
        if args.require_loader_guard and serial.count("ALINATIVE: pre-routed ALi audio unavailable") != 1:
            raise SystemExit("native audio candidate did not refuse the absent route")
        expected_refusals = 6 if args.require_loader_guard else 5
        if reports != [missing, legacy, held, held, missing] or serial.count("Error: VSBHDA not installed.") != expected_refusals:
            raise SystemExit("ALISTAND playback exclusion failed")

    if args.vsbhda_dir:
        qpiemu = pinned(args.vsbhda_dir / "QPIEMU.DLL",
                        "005ed2b78820043cbc740e655c4821a9c9bfd8695391a7a05a8ae8799727de26")
        hdpmi = pinned(args.hdpmi,
                       "f6913b490ef30b709d94323889e2f857aa0d1bee0638e09ba6d9a917d3cb34e8")
        vsb = "VSBHDA /DF:ALIPREV.DRV /B2 > COM1"
        commands = [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1",
            vsb,
            "JLOAD ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            vsb, vsb,
            "JLOAD -u ALIAUD.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            vsb,
            *COMMANDS[-6:],
        ]
        serial = run(args.base, [
            *common, (qpiemu, "QPIEMU.DLL"), (hdpmi, "HDPMI32I.EXE"),
            (args.vsbhda_dir / "ALIPREV.DRV", "ALIPREV.DRV"),
            (args.vsbhda_dir / "VSBHDA.EXE", "VSBHDA.EXE"),
        ], commands)
        preview = [line.strip() for line in serial.splitlines() if line.startswith("ALIPREV:")]
        missing = "ALIPREV: standalone provider not found"
        grade = "ALIPREV: ABI 1.0 inventory only; no playback lease"
        if (preview != [missing, grade, grade, missing]
                or serial.count("Error: VSBHDA not installed.") != 4):
            raise SystemExit("VSBHDA standalone consumer ABI or lifetime mismatch")


    if args.require_route_evidence:
        drop = ROOT / "out/ali-evidence"
        commands = [
            "ALISCHK /E > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            "JLOAD ALIEVID.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /G > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /g > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /E > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /e > COM1", "IF ERRORLEVEL 2 GOTO BAD", "IF NOT ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /eX > COM1", "IF ERRORLEVEL 9 GOTO BAD", "IF NOT ERRORLEVEL 8 GOTO BAD",
            "ALIEVTST > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "JLOAD -u ALIEVID.JLM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ALISCHK /E > COM1", "IF ERRORLEVEL 10 GOTO BAD", "IF NOT ERRORLEVEL 9 GOTO BAD",
            *COMMANDS[-6:],
        ]
        serial = run(args.base, [(drop / name, name)
                     for name in ("ALIEVID.JLM", "ALISCHK.COM", "ALIEVTST.COM")], commands)
        replies = [line.strip() for line in serial.splitlines() if line.startswith("ALISCHK: status=")]
        if (replies != ["ALISCHK: status=" + str(code) for code in (9, 1, 1, 1, 8, 9)]
                or "ALISCHK: BAR0=" in serial or "ALIEVID-REFUSALS-PASS" not in serial):
            raise SystemExit("ALIEVID read-only provider/refusal matrix failed")


if __name__ == "__main__":
    main()
