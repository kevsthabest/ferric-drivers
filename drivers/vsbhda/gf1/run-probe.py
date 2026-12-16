"""Run only isolated real- and protected-mode GUS scalar word tests."""
from pathlib import Path
import hashlib
import io
import runpy
import subprocess
import sys
import zipfile

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, program, qpi, ich = map(Path, sys.argv[1:])
archive = subprocess.check_output(["curl", "--proto", "=https", "-fsSL", "--max-time", "45",
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip"])
with zipfile.ZipFile(io.BytesIO(archive)) as z:
    host = z.read("BIN/HDPMI32i.EXE")
if hashlib.sha256(host).hexdigest() != "5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058":
    raise SystemExit("Unexpected HDPMI fixture")
serial = smoke["run"](base, [(program,"GUSPROBE.EXE"), (qpi,"QPIEMU.DLL"), (program.with_name("GUSGUEST.COM"),"GUSGUEST.COM")], [
    "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "HDPMI32I -r > COM1",
    "GUSPROBE /FGUSPM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FGUSRM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FSBDMA > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FGUSDMA > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FGUSIRQ > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSPROBE /FGUSRES > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSGUEST 1 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "GUSGUEST 2 > COM1", "IF ERRORLEVEL 1 GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
    ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
    ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
], fixtures=[("HDPMI32I.EXE",host)])
for marker in ("HDPMI32 now resident", "GUSPROBE: stock SB VDMA control PASS", "GUSPROBE: QPI word PASS", "GUSPROBE: HDPMI word PASS", "GUSPROBE: HDPMI DMA3 and V86 IRQ7 through PCM seam PASS", "GUSPROBE: timer-driven guest IRQ7 with virtual EOI PASS",
               "GUSPROBE: resident V86 IRQ7 test installed",
               "GUSGUEST 1: independent IRQ7 PASS", "GUSGUEST 2: independent IRQ7 PASS"):
    if marker not in serial:
        raise SystemExit("Missing GUS probe evidence: " + marker)


# Independent QEMU boot: same executable, but an emulated Intel 82801AA AC97 codec and a WAV
# sink. Limit our process override to this one smoke-helper invocation.
import struct
import tempfile
import types
import wave

for shared in (False, True):
    with tempfile.TemporaryDirectory(prefix="gus-wav-") as temp:
        wave_path = Path(temp) / "gus.wav"

        def launch(command, *args, **kwargs):
            assert command[0] == "qemu-system-i386"
            return subprocess.Popen(command + [
                "-audiodev", f"wav,id=gus,path={wave_path}",
                "-device", "AC97,audiodev=gus",
            ], *args, **kwargs)

        original = smoke["run"]
        runner = types.FunctionType(original.__code__, {
            **original.__globals__,
            "subprocess": types.SimpleNamespace(
                Popen=launch, run=subprocess.run, DEVNULL=subprocess.DEVNULL,
                TimeoutExpired=subprocess.TimeoutExpired,
            ),
        }, argdefs=original.__defaults__)
        guest_failure = None
        try:
            wav_serial = runner(base, [(program,"GUSPROBE.EXE"), (qpi,"QPIEMU.DLL"), (ich,"ICH.DRV")], [
                "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
                "HDPMI32I -r > COM1",
                ("GUSPROBE /FGUSSHARED > COM1" if shared else "GUSPROBE /FGUSWAV > COM1"), "IF ERRORLEVEL 1 GOTO BAD",
                "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
                ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
                ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
            ], fixtures=[("HDPMI32I.EXE",host)])
            marker = "GUSPROBE: shared SB DMA1 and GF1 DMA3 with WAV submission PASS" if shared else "GUSPROBE: GUS backend WAV submission PASS"
            if marker not in wav_serial:
                raise SystemExit("Missing GUS backend submission marker")
        except SystemExit as exc:
            guest_failure = exc
            print(f"GUSPROBE: guest result failed; inspecting captured WAV anyway: {exc}")
        with wave.open(str(wave_path),"rb") as capture:
            if capture.getnchannels()!=2 or capture.getsampwidth()!=2:
                raise SystemExit("Unexpected GUS capture format")
            data=capture.readframes(capture.getnframes())
            rate=capture.getframerate()
        pairs=list(struct.iter_unpack("<hh",data))
        left=sum(abs(l) for l,r in pairs)
        right=sum(abs(r) for l,r in pairs)
        active=sum(abs(r)>300 for l,r in pairs)
        signs=[r>300 for l,r in pairs if abs(r)>300]
        cycles=sum(a and not b for a,b in zip(signs, signs[1:]))
        print(f"GUSPROBE: WAV diagnostic rate={rate} frames={len(pairs)} left={left} right={right} active={active} cycles={cycles}")
        if guest_failure is not None:
            raise guest_failure
        if active < rate//10 or right <= 10*left or not 40 <= cycles <= 500:
            raise SystemExit(f"Missing GUS tone: left={left} right={right} active={active} cycles={cycles}")
        print(f"GUSPROBE: {'shared DMA' if shared else 'private DMA'} backend WAV captured stereo {rate} Hz, right samples={active}, cycles={cycles} PASS")
        (base.parent/("GUSSHARED.WAV" if shared else "GUSPROOF.WAV")).write_bytes(wave_path.read_bytes())
