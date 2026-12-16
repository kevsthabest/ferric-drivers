#!/usr/bin/env python3
"""Prove VSBHDA's real SB DMA/IRQ and timer delivery with an emulated AC97 backend."""
from array import array
from math import cos, sin, pi
from pathlib import Path
import runpy
import sys
import tempfile
import wave

root = Path(__file__).resolve().parents[3]
smoke = runpy.run_path(str(root / "crates/ferric-audio-provider/qemu-smoke.py"))
base, executable, qpi = map(Path, sys.argv[1:])


def verify_wave(path, music):
    with wave.open(str(path), "rb") as wav:
        assert wav.getsampwidth() == 2 and wav.getnchannels() == 2, "expected signed 16-bit stereo"
        rate = wav.getframerate()
        data = array("h", wav.readframes(wav.getnframes()))
    if sys.byteorder != "little":
        data.byteswap()
    left = data[::2]
    for tone, required in [(22050 / 32, True), (22050 / 64, music)]:
        verify_tone(left, rate, tone, required)


def verify_tone(left, rate, tone, required):
    n = 4096
    ref = [(cos(2*pi*tone*i/rate), sin(2*pi*tone*i/rate)) for i in range(n)]
    # A square wave has harmonics. Require strong energy at the intended
    # fundamental in two non-overlapping windows, not just mixer noise.
    hits = 0
    for start in range(0, len(left)-n+1, n):
        span = left[start:start+n]
        avg = sum(span)/n
        a = b = energy = 0
        for sample, (c, s) in zip(span, ref):
            v = sample-avg
            energy += v*v
            a += v*c
            b += v*s
        if energy/n > 250**2 and 2*(a*a+b*b)/(n*energy) > 0.25:
            hits += 1
    if (required and hits < 2) or (not required and hits):
        raise SystemExit(f"MPUSB: unexpected tone result {tone:.2f}Hz blocks={hits}, required={required}")
    print(f"MPUSB: backend WAV PASS tone={tone:.2f}Hz blocks={hits} required={required}", flush=True)


def run_voice(control, music, standard=False, pic=False, reverse=False, masks=False, period=False):
    name = "SB16+MPU+MIDI" if music else ("SB16-only" if control else "SB16+MPU")
    if standard:
        name = "standard-port RM client"
    with tempfile.TemporaryDirectory(prefix="mpusb-wav-") as tmp:
        wav = Path(tmp) / "SB.WAV"
        driver = executable.with_name("VSBHDA.EXE") if control else executable
        mode = " /FMPUMUSIC" if music else ("" if control else " /FMPUSB")
        if standard:
            mode = " /FMPUMASK" if masks else (" /FMPUPIC" if pic else " /FMPUSTD")
        if masks:
            name = "standard-port RM PIC mask lifecycle"
        if period:
            mode = " /FMPUPERIOD"
            name = "ICH period observation"
        font = " /SF:TONE.SF2" if music else ""
        client = "PICBAD.COM" if reverse else ("MPUPIC.COM" if pic else ("MPUSTD.COM" if standard else "MPUSB.COM"))
        guest = " /C" if control else ""
        if masks:
            client = "MPUMASK.COM"
        serial = smoke["run"](base,
            [(driver, "VSBDOS.EXE"), (qpi, "QPIEMU.DLL"),
             (executable.with_name("MPUSB.COM"), "MPUSB.COM"),
             (executable.with_name("ICH.DRV"), "ICH.DRV"),
             (executable.with_name("MPUSTD.COM"), "MPUSTD.COM"),
             *((executable.with_name("MPUPROG.COM"),"MPUPROG.COM") for _ in range(int(period))),
             *((executable.with_name(p),p) for p in ("MPUPIC.COM","PICCHECK.COM","PICBAD.COM","MPUMASK.COM") if pic)], [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1",
            "SET BLASTER=A220 I5 D1 H5 T6",
            f"VSBDOS{mode} /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048{font} > COM1",
            *(["MPUSTD.COM /N > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if control else []),
            f"{client}{guest} > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            *([] if control or standard else [
                "ECHO MPUSB: launching second independent client > COM1",
                "MPUSB.COM > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            ]),
            *([("PICCHECK.COM /N" if reverse else "PICCHECK.COM") + " > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if pic else []),
            *(["MPUSB.COM /W > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if music else []),
            *(["MPUPROG.COM > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if period else []),
            "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
            ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
        ], fixtures=[smoke["pair_host"]()] + ([("TONE.SF2", smoke["soundfont_fixture"]())] if music else []), memory_mib=256,
           extra_qemu=["-audiodev", f"wav,id=mpusink,path={wav}",
                       "-device", "AC97,audiodev=mpusink"])
        markers = ("MPUSB: SB16-only DMA and IRQ5 PASS",) if control else (
            "MPUSB: shared SB16/MPU fixture armed",
            "MPUSB: timed IRQ9 during SB16 DMA, followed by IRQ5 PASS",
        )
        if standard:
            markers = ("MPUSTD: standard MPU ports, timed IRQ9 during SB DMA, then IRQ5 PASS",)
            if pic:
                markers += (("MPUPIC: reversed specific EOIs rejected; BIOS clock PASS" if reverse else
                             "MPUPIC: both specific virtual EOIs and BIOS clock PASS"),)
        elif control:
            markers += ("MPUSTD: stock MPU port unowned PASS",)
        for marker in markers:
            if marker not in serial:
                raise SystemExit("Missing " + name + " result: " + marker)
        if not control and not standard:
            first, sep, second = serial.partition("MPUSB: launching second independent client")
            marker = markers[-1]
            if not sep or first.count(marker) != 1 or second.count(marker) != 1:
                raise SystemExit("MPUSB: expected fresh IRQ9 and IRQ5 in both clients")
        if music and "TSF: soundfont TONE.SF2" not in serial:
            raise SystemExit("MPUSB: synthetic SoundFont did not initialize")
        if period and "MPUPROG: ICH qualified IOC and no-lap descriptor progress PASS" not in serial:
            raise SystemExit("MPUSB: backend progress receipt missing")
        verify_wave(wav, music)
        print(f"MPUSB: {name} control and WAV PASS", flush=True)


errors = []
for control, music, standard, pic, reverse, masks, period in (
    (True, False, False, False, False, False, False), (False, False, False, False, False, False, False),
    (False, True, False, False, False, False, False), (False, False, True, False, False, False, False),
    (False, False, True, True, False, False, False), (False, False, True, True, True, False, False), (False, False, True, True, False, True, False), (False, True, False, False, False, False, True),
):
    try:
        run_voice(control, music, standard, pic, reverse, masks, period)
    except (SystemExit, OSError, AssertionError, wave.Error) as exc:
        errors.append(f"{'music' if music else ('SB16-only' if control else 'SB16+MPU')}: {exc}")
if errors:
    raise SystemExit("MPUSB: " + "; ".join(errors))


# A standalone synthetic score; never dispatches app IRQ9 from the audio IRQ.
def run_split(mode,target,stream=False,live=False):
    with tempfile.TemporaryDirectory(prefix="mpusplit-wav-") as tmp:
        wav = Path(tmp) / "SPLIT.WAV"
        serial = smoke["run"](base, [
            (executable,"VSBDOS.EXE"), (qpi,"QPIEMU.DLL"),
            (executable.with_name("ICH.DRV"),"ICH.DRV"),
            (executable.with_name("MPUSPLIT.COM"),"MPUSPLIT.COM"),
            *((executable.with_name(x),x) for x in (("MPULIVE.COM" if live else "MPUSTRM.COM"),"STRMCHK.COM") if stream),
        ], [
            "JLOAD QPIEMU.DLL > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "HDPMI32I -r > COM1", "SET BLASTER=A220 I5 D1 H5 T6",
            f"VSBDOS /{mode} /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 /SF:TONE.SF2 > COM1",
            *([("MPULIVE.COM" if live else "MPUSTRM.COM")+" > COM1", "IF ERRORLEVEL 1 GOTO BAD"] if stream else []),
            ("STRMCHK.COM" if stream else "MPUSPLIT.COM")+" > COM1", "IF ERRORLEVEL 1 GOTO BAD",
            "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO DONE",
            ":BAD", "ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE", "ECHO ALIAUD-SMOKE-DONE > COM1",
        ], fixtures=[smoke["pair_host"](),("TONE.SF2",smoke["soundfont_fixture"]())], memory_mib=256,
           extra_qemu=["-audiodev", f"wav,id=mpusplit,path={wav},out.frequency=48000", "-device", "AC97,audiodev=mpusplit"])
        assert "MPUSPLIT: scratch synthesis reached all exact PCM frame deadlines PASS" in serial
        if live:
            assert "MPULIVE: both standard track requests refilled during audio playback PASS" in serial
        elif stream:
            assert "MPUSTRM: two complete timed track events via ordinary MPU ports PASS" in serial
        with wave.open(str(wav),"rb") as f:
            assert (f.getsampwidth(),f.getnchannels(),f.getframerate()) == (2,2,48000)
            pcm = array("h",f.readframes(f.getnframes()))
        if sys.byteorder != "little":
            pcm.byteswap()
        left = pcm[::2]
        arrivals = []
        for freq in (22050/32,22050/16):
            n = 128
            ref = [(cos(2*pi*freq*i/48000),sin(2*pi*freq*i/48000)) for i in range(n)]
            hits = []
            for start in range(0,len(left)-n+1,16):
                span = left[start:start+n]
                avg = sum(span)/n
                power = sum((v-avg)**2 for v in span)
                a = sum((v-avg)*c for v,(c,_) in zip(span,ref))
                b = sum((v-avg)*s for v,(_,s) in zip(span,ref))
                if power/n > 250**2 and 2*(a*a+b*b)/(n*power) > 0.24:
                    hits.append(start)
            onset = next((start for start,next_start in zip(hits,hits[1:]) if next_start==start+16),None)
            assert onset is not None, f"MPUSPLIT: missing expected tone {freq:.2f}Hz"
            arrivals.append(onset)
        if live:
            assert 1400 <= hits[-1]-onset <= 12000, f"MPULIVE: sustained or missing released {freq:.2f}Hz note"
        gap = arrivals[1]-arrivals[0]
        assert target-96 <= gap <= target+96, f"{mode}: expected separation near {target} frames, measured {gap}"
        print(f"{mode}: captured distinct tone onsets {gap} frames apart (requested {target}) PASS")
    

run_split("FMPUSPLIT",240)
run_split("FMPUSTREAM",240,True)
run_split("FMPUSTREAMBP",480,True)
run_split("FMPUCONT",240,True,True)

if errors:
    raise SystemExit("MPUSB: " + "; ".join(errors))
