#!/usr/bin/env python3
"""Capture real SB DSP audio and GF1 from one disposable VSBHDA mixer."""
from math import cos, sin, pi
from pathlib import Path
from array import array
import hashlib
import io
import runpy
import subprocess
import sys
import tempfile
import re
import types
import wave
import zipfile

root=Path(__file__).resolve().parents[3]
smoke=runpy.run_path(str(root/"crates/ferric-audio-provider/qemu-smoke.py"))
base, drop, qpi=map(Path,sys.argv[1:])
archive=subprocess.check_output(["curl","--proto","=https","-fsSL","--max-time","45",
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip"])
with zipfile.ZipFile(io.BytesIO(archive)) as z:
    host=z.read("BIN/HDPMI32i.EXE")
assert hashlib.sha256(host).hexdigest()=="5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058"

def tone(path):
    with wave.open(str(path),"rb") as wav:
        assert wav.getsampwidth()==2
        rate, channels=wav.getframerate(),wav.getnchannels()
        data=array("h",wav.readframes(wav.getnframes()))
    if sys.byteorder!="little":
        data.byteswap()
    mono=data[::channels]
    n=2048
    all_hits=peak=0
    for start in range(0,len(mono)-n+1,n):
        chunk=mono[start:start+n]
        avg=sum(chunk)/n
        energy=sum((v-avg)**2 for v in chunk)
        peak=max(peak,int((energy/n)**0.5))
        if energy/n<200**2:
            continue
        for f in (410,420,430,440,450,460,470):
            a=sum((v-avg)*cos(2*pi*f*i/rate) for i,v in enumerate(chunk))
            b=sum((v-avg)*sin(2*pi*f*i/rate) for i,v in enumerate(chunk))
            if 2*(a*a+b*b)/(n*energy)>0.20:
                all_hits+=1
                break
    first=next((i for i,v in enumerate(mono) if abs(v)>200),None)
    # Report amplitude rise relative to each run's own plateau; capture
    # latency and resampling make this descriptive, not a cross-device spec.
    plateau=max((abs(v) for v in mono),default=0)
    settle=None if first is None else next((i-first for i in range(first,len(mono))
                                            if abs(mono[i])>=plateau*0.85),None)
    rise_ms=None if settle is None else round(settle*1000/rate,2)
    return all_hits,peak,rise_ms

for ramp in (True,False):
    for control in (True,False):
        with tempfile.TemporaryDirectory(prefix="gustone-") as tmp:
            wav=Path(tmp)/"gustone.wav"
            def launch(command,*args,**kwargs):
                assert command[0]=="qemu-system-i386"
                command=list(command)
                command[command.index("-m")+1]="256"
                devices=["-device","gus,audiodev=gt"] if control else ["-device","AC97,audiodev=gt"]
                return subprocess.Popen(command+["-audiodev",f"wav,id=gt,path={wav}"]+devices,*args,**kwargs)
            orig=smoke["run"]
            runner=types.FunctionType(orig.__code__,{**orig.__globals__,
                "subprocess":types.SimpleNamespace(Popen=launch,run=subprocess.run,
                    DEVNULL=subprocess.DEVNULL,TimeoutExpired=subprocess.TimeoutExpired)},
                argdefs=orig.__defaults__)
            commands=["HDPMI32I -r > COM1"] if control else [
                "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD","HDPMI32I -r > COM1",
                "SET BLASTER=A220 I5 D1 H5 T6",
                "GUSPROBE /FGUSPIO /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
                "IF ERRORLEVEL 1 GOTO BAD"]
            fixtures=[(drop/"GUSTONE.EXE","GUSTONE.EXE")]
            if not control:
                fixtures.extend([(drop/"GUSPROBE.EXE","GUSPROBE.EXE"),(drop/"GUSSTAT.COM","GUSSTAT.COM"),
                    (drop/"ICHIRQ.DRV","ICH.DRV"),(qpi,"QPIEMU.DLL")])
            serial=runner(base,fixtures,commands+[
                ("GUSTONE V=14" + ("" if ramp else " VOL=D") + " B=8 DUR=1200 W=SIN > COM1"),"IF ERRORLEVEL 1 GOTO BAD",
                *([] if control else ["GUSSTAT > COM1"]),
                "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",
                ":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
            ],fixtures=[("HDPMI32I.EXE",host)])
            assert "DRAM roundtrip present=1" in serial and "RESULT=DONE" in serial
            blocks,peak,rise=tone(wav)
            print(f"GUSTONE: control={control} ramp={ramp} tone blocks={blocks} RMS peak={peak} onset rise ms={rise}",flush=True)
            assert ("vol=ramp" if ramp else "vol=direct") in serial
            if control:
                assert blocks>=2,"native QEMU GUS control did not sound"
            else:
                di=re.search(r"GUSSTAT: first voice start diagnostics=([0-9A-F]{2})",serial)
                assert di, "missing separate model observer"
                flags=int(di[1],16)
                assert flags&0x80, "upstream never reached a GF1 voice start"
                assert not (flags&7), "GF1 voice start still refused"
                assert bool(flags&0x10)==ramp, "candidate ramp did not match the selected envelope"
                assert blocks>=2,"candidate did not produce the upstream tone"
                print("GUSTONE: candidate produced the upstream tone",flush=True)
            out=base.parent/("GUSTONE-"+("RAMP-" if ramp else "")+("REF.WAV" if control else "FERRIC.WAV"))
            out.write_bytes(wav.read_bytes())
            out.with_suffix(".TXT").write_text(serial)
