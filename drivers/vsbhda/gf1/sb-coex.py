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

def hits(path, control):
    with wave.open(str(path),"rb") as wav:
        assert wav.getnchannels()==2 and wav.getsampwidth()==2
        rate=wav.getframerate()
        buf=array("h",wav.readframes(wav.getnframes()))
    if sys.byteorder!="little":
        buf.byteswap()
    left=buf[::2]
    diff=[r-l for l,r in zip(left,buf[1::2])]
    n=4096
    refs=[[(cos(2*pi*f*i/rate),sin(2*pi*f*i/rate)) for i in range(n)]
          for f in (22050/32,500)]
    def strong(span,ref,threshold):
        avg=sum(span)/n
        a=b=e=0
        for v,(c,s) in zip(span,ref):
            v-=avg
            e+=v*v
            a+=v*c
            b+=v*s
        return e/n>threshold**2 and 2*(a*a+b*b)/(n*e)>0.22
    sb=gus=joint=0
    for i in range(0,len(left)-n+1,n):
        a=strong(left[i:i+n],refs[0],250)
        b=strong(diff[i:i+n],refs[1],250)
        sb+=a
        gus+=b
        joint+=a and b
    print(f"GUSSB: WAV blocks SB={sb} GF1={gus} overlap={joint} control={control}",flush=True)
    assert sb>=2 and (gus==0 if control else joint>=2), "missing or unexpected tone overlap"

for control in (True,False):
    with tempfile.TemporaryDirectory(prefix="gussb-wav-") as tmp:
        wav=Path(tmp)/"capture.wav"
        def launch(command,*args,**kwargs):
            assert command[0]=="qemu-system-i386"
            command=list(command)
            command[command.index("-m")+1]="256"
            return subprocess.Popen(command+["-audiodev",f"wav,id=gussb,path={wav}",
                "-device","AC97,audiodev=gussb"],*args,**kwargs)
        original=smoke["run"]
        wrapper=types.FunctionType(original.__code__,{**original.__globals__,
            "subprocess":types.SimpleNamespace(Popen=launch,run=subprocess.run,
                 DEVNULL=subprocess.DEVNULL,TimeoutExpired=subprocess.TimeoutExpired)},
            argdefs=original.__defaults__)
        mode="" if control else " /FGUSSB"
        driver="VSBHDA.EXE" if control else "GUSPROBE.EXE"
        serial=wrapper(base,[(drop/driver,"VSBDOS.EXE"),(qpi,"QPIEMU.DLL"),
            (drop/"GUSSB.COM","GUSSB.COM"),(drop/"ICHIRQ.DRV","ICH.DRV")],[
            "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD","HDPMI32I -r > COM1",
            "SET BLASTER=A220 I5 D1 H5 T6",
            f"VSBDOS{mode} /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
            "IF ERRORLEVEL 1 GOTO BAD",
            ("GUSSB C" if control else "GUSSB")+" > COM1","IF ERRORLEVEL 1 GOTO BAD",
            "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",
            ":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
        ],fixtures=[("HDPMI32I.EXE",host)])
        marker="GUSSB: SB16-only DMA and IRQ5 PASS" if control else "GUSSB: normal GF1 DMA triggered IRQ7 during stock SB16 DMA, then IRQ5 PASS"
        assert marker in serial
        hits(wav,control)
        (base.parent/("GUSSBCTL.WAV" if control else "GUSSB.WAV")).write_bytes(wav.read_bytes())
