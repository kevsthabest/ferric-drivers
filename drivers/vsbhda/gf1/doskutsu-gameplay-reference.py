#!/usr/bin/env python3
"""Native QEMU GUS reference and optional disposable Ferric comparison."""
from array import array
import hashlib
from io import BytesIO
from pathlib import Path, PurePosixPath
import re
import runpy
import struct
import subprocess
import sys
import tempfile
import threading
import time
import types
import wave
import zipfile

ROOT = Path(__file__).resolve().parents[3]
SMOKE = runpy.run_path(str(ROOT / "crates/ferric-audio-provider/qemu-smoke.py"))
PIN = "0b94d35472fb6b90cd5225c91665f1ff1822700b"
RAW = "https://raw.githubusercontent.com/ecliptik/doskutsu/" + PIN + "/"
RELEASE = "https://github.com/ecliptik/doskutsu/releases/download/v1.7.0/doskutsu-1.7.0.zip"
COMPANION = "https://www.cavestory.one/downloads/cavestoryen.zip"


def fetch(url, digest=None):
    try:
        blob = subprocess.check_output(
            ["curl", "--proto", "=https", "--proto-redir", "=https", "-fsSL",
             "--max-time", "45", url]
        )
    except subprocess.CalledProcessError as e:
        raise SystemExit(f"source fetch failed ({e.returncode}): {url}")
    if digest and hashlib.sha256(blob).hexdigest() != digest:
        raise SystemExit(f"SHA-256 mismatch: {url}")
    return blob


def data_from(z, target):
    """Extract only regular game data below its known DATA directory."""
    for item in z.infolist():
        parts = PurePosixPath(item.filename).parts
        if item.is_dir() or min(map(len, parts), default=0) == 0:
            continue
        if any(x in (".", "..", "/") or "\\" in x or ":" in x for x in parts):
            raise ValueError("unsafe member")
        indices = [i for i, x in enumerate(parts[:-1]) if x.lower() == "data"]
        if not indices:
            continue
        out = target.joinpath(*parts[indices[0] + 1:])
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(z.read(item))


def exactly(z, name):
    matches = [x for x in z.namelist() if PurePosixPath(x).name.upper() == name]
    if len(matches) != 1:
        raise ValueError(f"expected one {name}, got {len(matches)}")
    return z.read(matches[0])


def replay():
    # 50Hz gameplay, repeated Fire pulses with alternating jumps; zero-input tail.
    # NXEngine engine input order: jump=4, fire=5. This is new neutral input data.
    events = [(0, 0)]
    for i, tick in enumerate(range(50, 260, 20)):
        events.extend(((tick, (1 << 5) | ((1 << 4) if i % 2 else 0)), (tick + 8, 0)))
    events.append((320, 0))
    return struct.pack("<7sBIII", b"DTASv1\n", 1, 0, 0, len(events)) + b"".join(
        struct.pack("<II", *event) for event in events
    )


def medium(tmp, game):
    disk = tmp / "game.img"
    sectors, start = 131072, 2048
    mbr = bytearray(512)
    struct.pack_into("<B3sB3sII", mbr, 446, 0, b"\0\x02\0", 0x06, b"\xfe\xff\xff", start, sectors-start)
    mbr[510:512] = b"\x55\xaa"
    with disk.open("wb") as f:
        f.write(mbr)
        f.truncate(sectors * 512)
    part = f"{disk}@@{start * 512}"
    subprocess.run(["mformat","-i",part,"-T",str(sectors-start),"-h","16","-s","63","::"],check=True)
    subprocess.run(["mcopy","-s","-i",part,*map(str,game.iterdir()),"::"],check=True)
    return disk, part


def wav_stats(path, after_bytes=0):
    if not path.exists():
        return 0, 0, 0
    with wave.open(str(path), "rb") as src:
        if src.getsampwidth() != 2 or src.getframerate() != 48000:
            raise ValueError("expected identical 48 kHz PCM16 capture")
        frames = src.getnframes()
        # Byte watermark includes the header, conservatively treating it as
        # PCM data. Exclude another half second for host/device buffering.
        skip = after_bytes // (2 * src.getnchannels()) + (src.getframerate() // 2 if after_bytes else 0)
        src.setpos(min(frames, skip))
        pcm = array("h", src.readframes(frames - src.tell()))
    if sys.byteorder != "little":
        pcm.byteswap()
    return frames, sum(abs(x) > 300 for x in pcm), max((abs(x) for x in pcm), default=0)


def run(base, tmp, game, mute, candidate=None):
    name = ("FERRIC-MUTED" if mute else "FERRIC") if candidate else ("MUTED" if mute else "GUS")
    cfg = ("AUDIO_BACKEND=gus\r\nMUSIC_OFF=1\r\n" + ("SFX_OFF=1\r\n" if mute else ""))
    (game / "DOSKUTSU.CFG").write_bytes(cfg.encode("ascii"))
    disk, part = medium(tmp, game)
    capture = tmp / "native.wav"
    live = []
    watchers = []
    def launch(command, *args, **kwargs):
        command = list(command)
        command[command.index("-m") + 1] = "256"
        proc = subprocess.Popen(command + ["-drive", f"file={disk},format=raw,if=ide,index=0",
                               "-audiodev", f"wav,id=st,path={capture},out.frequency=48000",
                               "-device", "AC97,audiodev=st" if candidate else "gus,audiodev=st"], *args, **kwargs)
        def observe():
            # Read-only FAT snapshots from the host. A marker only counts if
            # observed while QEMU is actually running, never at cleanup.
            paths = ("::/LOGS/PLY.LOG", "::/DOSKUTSU/LOGS/PLY.LOG",
                     "::/DOSKUTSU/PLY.LOG", "::/PLY.LOG")
            while proc.poll() is None:
                for path in paths:
                    result = subprocess.run(["mtype", "-i", part, path], capture_output=True)
                    if (re.search(rb"entering\s+stage\s+13\s*:", result.stdout, re.I)
                            and proc.poll() is None and capture.exists()):
                        live.append(capture.stat().st_size)
                        return
                time.sleep(.10)
        thread = threading.Thread(target=observe, daemon=True)
        watchers.append(thread)
        thread.start()
        return proc
    orig = SMOKE["run"]
    runner = types.FunctionType(orig.__code__, {**orig.__globals__,
        "subprocess": types.SimpleNamespace(Popen=launch, run=subprocess.run,
        DEVNULL=subprocess.DEVNULL, TimeoutExpired=subprocess.TimeoutExpired)},
        argdefs=orig.__defaults__)
    files = []
    setup = []
    observe_after = []
    if candidate:
        drop, qpi, dpmi = candidate
        files = [(drop / "GUSXFER.EXE", "GUSXFER.EXE"), (drop / "ICHIRQ.DRV", "ICH.DRV"),
                 (drop / "GUSSTAT.COM", "GUSSTAT.COM"), (qpi, "QPIEMU.DLL"), (dpmi, "HDPMI32I.EXE")]
        setup = [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            # The resident host prints its status but does not guarantee a
            # DOS success ERRORLEVEL. Preserve the exact #268 invocation.
            "HDPMI32I -r > COM1",
            "SET BLASTER=A220 I5 D1 H5 T6",
            "ECHO FERRIC-DOSKUTSU-STARTING > COM1",
            "GUSXFER /FGUSIRQ7 /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
            "IF ERRORLEVEL 1 GOTO BAD", "ECHO FERRIC-DOSKUTSU-RESIDENT > COM1",
            "SET BLASTER=",
        ]
        # This existing read-only observer runs after the game has exited.
        # The game itself never invokes a private port or the test transfer pump.
        observe_after = ["A:\\GUSSTAT.COM > COM1"]
    commands = [
        "IF '%1'=='GO' GOTO RUN",
        "COMMAND /E:2048 /C A:\\AUTOEXEC.BAT GO", "GOTO END", ":RUN",
        "SET ULTRASND=240,3,3,7,7", "SET ULTRADIR=C:\\ULTRASND",
        "SET DOSKUTSU_WARP_STAGE=12", "SET DOSKUTSU_WARP_X=37",
        "SET DOSKUTSU_WARP_Y=11", "SET DOSKUTSU_WARP_LOADOUT=1",
        "SET DOSKUTSU_TAS_PRNG_SEED=0", "SET DOSKUTSU_TAS_REPLAY=PLAY.TAS",
        "SET DOSKUTSU_LOG_TAG=PLY",
        *setup, "C:", "ECHO DOSKUTSU-GAMEPLAY-START > COM1", "DOSKUTSU.EXE",
        "IF ERRORLEVEL 1 GOTO GAMEBAD", *observe_after,
        "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO END",
        ":GAMEBAD", *observe_after, "GOTO BAD",
        ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1", ":END",
        "ECHO ALIAUD-SMOKE-DONE > COM1",
    ]
    failure = None
    serial = ""
    try:
        serial = runner(base, files, commands)
    except SystemExit as e:
        failure = e
    for thread in watchers:
        thread.join(timeout=2)
    visits = []
    for folder in ("::/", "::/LOGS/", "::/DOSKUTSU/", "::/DOSKUTSU/LOGS/"):
        listing = subprocess.run(["mdir", "-b", "-i", part, folder + "*.LOG"], capture_output=True)
        for path in listing.stdout.decode("ascii", "ignore").splitlines():
            path = path.strip()
            if not path.upper().endswith(".LOG"):
                continue
            result = subprocess.run(["mtype", "-i", part, path], capture_output=True)
            if result.returncode == 0:
                print(f"DOSKUTSU {name}: reviewed guest log {PurePosixPath(path).name}", flush=True)
                visits.append(result.stdout.decode("cp437", "replace"))
    trace = "\n".join(visits)
    # Expose normalized protocol metadata only; no transcript, assets or capture.
    stages = [int(n) for n in re.findall(r"entering\s+stage\s*[=:>#( ]*([0-9]+)", trace, re.I)]
    warp = bool(re.search(r"warp.{0,64}\b12\b", trace, re.I))
    replay_opened = "replay opened" in trace.lower()
    gf1 = re.search(r"GUS GF1 detect: present=(\d+) base=(0x[0-9a-f]+) irq=(\d+) "
                    r"dma=(\d+) dram=(\d+)KB voices=(\d+) rate=(\d+)Hz", trace, re.I)
    up = re.search(r"GUS device up: [^\r\n]*upload=(\w+)", trace, re.I)
    detected = gf1.groups() if gf1 else None
    transport = up.group(1).lower() if up else None
    print(f"DOSKUTSU {name}: game-reported GF1 "
          f"(present, base, irq, dma, KiB, voices, rate_Hz)={detected}, upload={transport}", flush=True)
    print(f"DOSKUTSU {name}: stages={stages}, warp12={warp}, replay_opened={replay_opened}",
          flush=True)
    # On this exact release the authored replay reports stages 72 -> 13 -> 18,
    # not the requested First Cave warp. Require both gameplay map loads,
    # not title/startup audio, and do not claim that stage 12 ran.
    gameplay = any(stages[i:i + 2] == [13, 18] for i in range(len(stages) - 1))
    end = "end-of-replay auto-exit" in trace
    frames, total_audible, peak = wav_stats(capture)
    gameplay_audible = wav_stats(capture, max(1, live[0]))[1] if live else None
    print(f"DOSKUTSU {name}: gameplay={gameplay} TAS exit={end}, "
          f"frames={frames} total_active={total_audible} peak={peak} "
          f"live_stage13_wav_bytes={live[0] if live else None} "
          f"post_stage_guard_active={gameplay_audible}", flush=True)
    if failure:
        raise failure
    if not gameplay or not replay_opened or not end:
        raise SystemExit("required gameplay stage transition or replay completion not established")
    if not live:
        raise SystemExit("real-time gameplay marker unavailable; whole-capture PCM is inconclusive")
    if mute and total_audible:
        raise SystemExit("SFX-off control not silent")
    if not mute and (not gf1 or detected[:4] != ("1", "0x240", "7", "3") or transport != "pio"):
        raise SystemExit("game did not attest the native GF1 PIO backend")
    if candidate:
        if ("FERRIC-DOSKUTSU-RESIDENT" not in serial or "GUSSTAT:" not in serial
                or "HDPMI32 now resident" not in serial):
            raise SystemExit("Ferric residency or post-run GF1 observer not confirmed")
        # Report compatibility honestly rather than silently calling no audio good.
        # Comparing stock game output does not involve a private pump.
        print(f"DOSKUTSU {name} {'AUDIBLE' if gameplay_audible >= 300 else 'SILENT'} "
              f"after gameplay guard, samples={gameplay_audible}", flush=True)
        if not mute and gameplay_audible < 300:
            raise SystemExit("Ferric GF1 PIO detected, but no gameplay effects")
    elif not mute and gameplay_audible < 300:
        raise SystemExit("native GUS did not produce PCM after the live gameplay marker and guard")
    return stages


def main():
    base = Path(sys.argv[1]).resolve()
    comparison = tuple(Path(x).resolve() for x in sys.argv[2:])
    if len(comparison) not in (0, 4):
        raise SystemExit("usage: doskutsu-gameplay-reference.py native.img [ferric.img drop QPIEMU HDPMI]")
    if comparison:
        assert hashlib.sha256(comparison[3].read_bytes()).hexdigest() == (
            "5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058"
        )
        for binary in (comparison[1] / "GUSXFER.EXE", comparison[1] / "ICHIRQ.DRV"):
            print(f"DOSKUTSU FERRIC {binary.name} SHA256={hashlib.sha256(binary.read_bytes()).hexdigest()}",
                  flush=True)
    with tempfile.TemporaryDirectory(prefix="doskutsu-gameplay-") as d:
        tmp = Path(d)
        game = tmp / "game"
        game.mkdir()
        data = game / "DATA"
        with zipfile.ZipFile(BytesIO(fetch(COMPANION,
            "aa87fa30bee9b4980640c7e104791354e0f1f6411ee0d45a70af70046aa0685f"))) as z:
            data_from(z, data)
            source = tmp / "Doukutsu.exe"
            source.write_bytes(exactly(z, "DOUKUTSU.EXE"))
        with zipfile.ZipFile(BytesIO(fetch(RELEASE,
            "e2afb78be5d7bca0d07653fdad0761f63124f8f5c20a9044f80417b257475fbd"))) as z:
            data_from(z, data)
            for name in ("DOSKUTSU.EXE", "CWSDPMI.EXE"):
                out = exactly(z, name)
                (game / name).write_bytes(out)
                print(f"DOSKUTSU {name}: sha256={hashlib.sha256(out).hexdigest()} length={len(out)}", flush=True)
        for rel, args in (
            ("scripts/extract-pxt.py", [source, data / "pxt"]),
            ("scripts/extract-engine-data.py", [source, data]),
            ("tools/build-master-palette.py", [data]),
            ("scripts/rename-user-data-83.sh", [data]),
        ):
            script = tmp / PurePosixPath(rel).name
            script.write_bytes(fetch(RAW + rel))
            subprocess.run(["bash" if script.suffix == ".sh" else sys.executable,
                            str(script), *map(str, args)], check=True, cwd=tmp,
                           stdout=subprocess.DEVNULL)
        source.unlink()
        (game / "PLAY.TAS").write_bytes(replay())
        for path in (game / "LOGS", game / "DOSKUTSU" / "LOGS"):
            path.mkdir(parents=True)
        failures, sequences = [], []
        for mute in (False, True):
            try:
                with tempfile.TemporaryDirectory(dir=tmp) as run_dir:
                    sequences.append(run(base, Path(run_dir), game, mute))
            except (ValueError, SystemExit) as error:
                failures.append(str(error))
        if failures:
            raise SystemExit("; ".join(failures))
        if sequences[0] != sequences[1]:
            raise SystemExit("SFX-enabled and muted runs reached different stages")
        print(f"DOSKUTSU NATIVE REFERENCE PASS: matching gameplay stages {sequences[0]}, "
              "native GUS SFX audible, SFX-off silent", flush=True)
        if comparison:
            for mute in (False, True):
                with tempfile.TemporaryDirectory(dir=tmp) as run_dir:
                    candidate_stages = run(comparison[0], Path(run_dir), game, mute, comparison[1:])
                if candidate_stages != sequences[0]:
                    raise SystemExit("Ferric and native GUS observed different game stages")
            print("DOSKUTSU COMPARISON PASS: native and Ferric GF1 PIO gameplay audible; "
                  "both SFX-off controls silent at 48 kHz capture", flush=True)


if __name__ == "__main__":
    main()
