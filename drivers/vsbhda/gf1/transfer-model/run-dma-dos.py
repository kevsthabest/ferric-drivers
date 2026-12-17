#!/usr/bin/env python3
"""Check fixture-owned repeated FreeDOS uploads and AC97 output in QEMU only."""
from array import array
import hashlib
import io
from math import cos, pi, sin
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import types
import wave
import zipfile

ROOT=Path(__file__).resolve().parents[4]
smoke=runpy.run_path(str(ROOT/"crates/ferric-audio-provider/qemu-smoke.py"))
base, drop, qpi=map(Path,sys.argv[1:4])
right_slot=int(sys.argv[4])
assert right_slot in (1,31)
mode=sys.argv[5] if len(sys.argv)>5 else 'manual'
assert mode in ('manual','auto','none','irq')
mode_arg={'manual':'/FGUSXFER','auto':'/FGUSAUTO','none':'/FGUSNP','irq':'/FGUSIRQ7'}[mode]
print(f'GF1DMA: mode={mode} slots=0/{right_slot}',flush=True)
archive=subprocess.check_output(["curl","--proto","=https","-fsSL","--max-time","45",
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip"])
with zipfile.ZipFile(io.BytesIO(archive)) as z:
    host=z.read("BIN/HDPMI32i.EXE")
assert hashlib.sha256(host).hexdigest()=="5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058"

def qualify(path):
    with wave.open(str(path),"rb") as src:
        assert src.getnchannels()==2 and src.getsampwidth()==2
        rate=src.getframerate()
        pcm=array("h",src.readframes(src.getnframes()))
    if sys.byteorder!="little":
        pcm.byteswap()
    n=2048
    refs={f: [(cos(2*pi*f*i/rate),sin(2*pi*f*i/rate)) for i in range(n)] for f in (500,750)}
    def measure(sequence,f):
        mean=sum(sequence)/n
        s=[v-mean for v in sequence]
        e=sum(v*v for v in s)
        if e/n<160**2:
            return False,True
        a=sum(v*c for v,(c,_) in zip(s,refs[f]))
        b=sum(v*c for v,(_,c) in zip(s,refs[f]))
        return 2*(a*a+b*b)/(n*e)>0.32,False
    overlap=left=quiet=0
    for i in range(0,len(pcm)-2*n+1,2*n):
        l,lquiet=measure(pcm[i:i+2*n:2],500)
        r,rquiet=measure(pcm[i+1:i+2*n:2],750)
        if l and r:
            assert not left,"unexpected right restart"
            overlap+=1
        if l and rquiet and overlap>=3:
            assert not quiet,"unexpected left restart"
            left+=1
        if lquiet and rquiet and left>=3:
            quiet+=1
    assert min(overlap,left,quiet)>=3,(overlap,left,quiet)
    print(f"GF1DMA: slots 0/{right_slot} 500/750Hz WAV overlap={overlap} left-only={left} quiet={quiet} PASS")

with tempfile.TemporaryDirectory(prefix="gf1-dma-dos-") as d:
    d=Path(d)
    wav=d/"xfer.wav"
    guest=d/"GF1DMA.COM"
    defines={"manual":[],"auto":["-DAUTO_DMA=1"],"none":["-DNO_DMA=1"],"irq":["-DIRQ_DMA=1"]}[mode]
    subprocess.run(["nasm",f"-DRIGHT_SLOT={right_slot}",*defines,"-f","bin",str(Path(__file__).with_name("multi-dma-dos.asm")),
                    "-o",str(guest)],check=True)
    def launch(command,*args,**kwargs):
        assert command[0]=="qemu-system-i386"
        command=list(command)
        command[command.index("-m")+1]="256"
        return subprocess.Popen(command+["-audiodev",f"wav,id=gf1,path={wav}",
            "-device","AC97,audiodev=gf1"],*args,**kwargs)
    orig=smoke["run"]
    runner=types.FunctionType(orig.__code__,{**orig.__globals__,
        "subprocess":types.SimpleNamespace(Popen=launch,run=subprocess.run,
             DEVNULL=subprocess.DEVNULL,TimeoutExpired=subprocess.TimeoutExpired)},
        argdefs=orig.__defaults__)
    serial=runner(base,[(guest,"GF1DMA.COM"),(drop/"GUSXFER.EXE","GUSXFER.EXE"),
        (drop/"ICHIRQ.DRV","ICH.DRV"),(qpi,"QPIEMU.DLL")],[
        "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD","HDPMI32I -r > COM1",
        "SET BLASTER=A220 I5 D1 H5 T6",
        f"GUSXFER {mode_arg} /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
        "IF ERRORLEVEL 1 GOTO BAD","GF1DMA > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",
        ":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
    ],fixtures=[("HDPMI32I.EXE",host)])
    if mode=="irq":
        assert serial.count("GF1IRQ7: masked completion, exactly one ordinary IRQ7, exact bytes and specific EOI PASS")==1,serial
        assert "GF1DMA: both voices" not in serial,serial
        sys.exit(0)
    if mode=="none":
        assert serial.count("GUSXFER: negative control: no transfer service armed")==1,serial
        assert serial.count("GF1DMA: BIOS ticked; ordinary status polls did not advance an unserviced transfer PASS")==1,serial
        assert "GF1DMA: both voices" not in serial,serial
        if wav.exists():
            with wave.open(str(wav),"rb") as src:
                assert src.getsampwidth()==2
                pcm=array("h",src.readframes(src.getnframes()))
            if sys.byteorder!="little": pcm.byteswap()
            assert max((abs(x) for x in pcm),default=0)<160
        print("GF1DMA: no-service WAV remained silent PASS")
        sys.exit(0)
    armed={"manual":"resident polling-transfer mixer armed",
           "auto":"resident BIOS-clock transfer mixer armed"}[mode]
    markers=["GUSXFER: "+armed,
             "GF1DMA: two uploads, masked wait, TC and complete DRAM readback PASS"]
    if mode=="auto":
        markers.append("GF1DMA: four bounded BIOS service slices before either voice started PASS")
    markers.extend(["GF1DMA: both voices","GF1DMA: left only","GF1DMA: both stopped"])
    assert all(serial.count(marker)==1 for marker in markers),serial
    offsets=[serial.index(marker) for marker in markers]
    assert offsets==sorted(offsets)
    qualify(wav)
