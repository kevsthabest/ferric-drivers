#!/usr/bin/env python3
"""Measure generated two-voice GF1 PCM from actual FreeDOS VSBHDA /FGUSPIO."""
from math import cos, sin, pi
from pathlib import Path
from array import array
import hashlib
import io
import struct
import runpy
import subprocess
import sys
import tempfile
import types
import wave
import zipfile

root=Path(__file__).resolve().parents[3]
smoke=runpy.run_path(str(root/"crates/ferric-audio-provider/qemu-smoke.py"))
base, drop, qpi, fres=map(Path,sys.argv[1:])
archive=subprocess.check_output(["curl","--proto","=https","-fsSL","--max-time","45",
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip"])
with zipfile.ZipFile(io.BytesIO(archive)) as z:
    host=z.read("BIN/HDPMI32i.EXE")
assert hashlib.sha256(host).hexdigest()=="5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058"

def qualify(path):
    with wave.open(str(path),"rb") as audio:
        assert audio.getnchannels()==2 and audio.getsampwidth()==2
        rate=audio.getframerate()
        data=array("h",audio.readframes(audio.getnframes()))
    if sys.byteorder!="little":
        data.byteswap()
    n=2048
    bases={f:([cos(2*pi*f*i/rate) for i in range(n)],
              [sin(2*pi*f*i/rate) for i in range(n)]) for f in (500,750)}
    def measure(samples,f):
        avg=sum(samples)/n
        centered=[x-avg for x in samples]
        energy=sum(x*x for x in centered)
        if energy/n < 160**2:
            return False,(energy/n)**0.5
        alpha,beta=bases[f]
        a=sum(x*y for x,y in zip(centered,alpha))
        b=sum(x*y for x,y in zip(centered,beta))
        return 2*(a*a+b*b)/(n*energy)>0.32,(energy/n)**0.5
    phase=overlap=left_only=quiet=0
    for i in range(0,len(data)-2*n+1,2*n):
        l,lr=measure(data[i:i+2*n:2],500)
        r,rr=measure(data[i+1:i+2*n:2],750)
        if l and r:
            assert phase<2,"right tone restarted after its stop"
            phase=1
            overlap+=1
        if l and rr<160 and overlap>=3:
            phase=2
            left_only+=1
        if lr<160 and rr<160 and left_only>=3:
            quiet+=1
    assert min(overlap,left_only,quiet)>=3,(overlap,left_only,quiet)
    return f"GF1PAIR: 500/750Hz stereo overlap={overlap}; left after right stop={left_only}; quiet after last stop={quiet}"

with tempfile.TemporaryDirectory(prefix="gf1-pair-") as tmp:
    wav=Path(tmp)/"pair.wav"
    guest=Path(tmp)/"GF1PAIR.COM"
    subprocess.run(["nasm","-f","bin",str(Path(__file__).with_suffix(".asm")),
                    "-o",str(guest)],check=True)
    # Build a test-only *Jemm JLM*, since a chained DOS INT2F TSR does
    # not provide the same FD0D discovery behavior in the V86 route.
    # The ordinary matching ALIASET.JLM remains unchanged and is tested below.
    obj=Path(tmp)/"busy.obj"
    dll=Path(tmp)/"busy.dll"
    busy=Path(tmp)/"ALIBUSY.JLM"
    subprocess.run(["nasm","-DAUDIO_SETUP=1","-DGUS_TEST_BUSY=1","-f","win32",
                    "-o",str(obj),str(root/"crates/ferric-audio-provider/asm/aliaud_jlm.asm")],check=True)
    subprocess.run(["wlink","format","windows","nt","dll","runtime","native",
                    "file",f"{obj},{(base.parent/'aliaset_core.obj').resolve()}",
                    "name",str(dll),"option","start=DllMain,quiet","export","_ddb.1"],check=True)
    payload=bytearray(dll.read_bytes())
    offset,=struct.unpack_from("<I",payload,60)
    assert payload[offset:offset+4] == b"PE\0\0"
    payload[offset+1]=ord("X")
    busy.write_bytes(payload)
    def launch(command,*args,**kwargs):
        assert command[0]=="qemu-system-i386"
        command=list(command)
        command[command.index("-m")+1]="256"
        return subprocess.Popen(command+["-audiodev",f"wav,id=gt,path={wav}",
            "-device","AC97,audiodev=gt"],*args,**kwargs)
    orig=smoke["run"]
    runner=types.FunctionType(orig.__code__,{**orig.__globals__,
        "subprocess":types.SimpleNamespace(Popen=launch,run=subprocess.run,
            DEVNULL=subprocess.DEVNULL,TimeoutExpired=subprocess.TimeoutExpired)},
        argdefs=orig.__defaults__)
    # Use the real same-build ALIASET JLM, not the busy DOS INT2F stub.
    # ICH QEMU has no native ALi, so provider *discovery* must succeed while
    # the passive op5 route check safely refuses status 1.
    discovery=orig(base,[(guest,"GF1PAIR.COM"),(drop/"GUSALI.EXE","GUSALI.EXE"),
        (base.parent/"ALIASET.JLM","ALIASET.JLM"),(base.parent/"ALISCHK.COM","ALISCHK.COM"),
        (fres,"FRES.JLM"),(qpi,"QPIEMU.DLL")],[
        "JLOAD FRES.JLM > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD ALIASET.JLM > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "HDPMI32I -r > COM1",
        "ALISCHK /G > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "SET BLASTER=","GUSALI /FGUSCHECK > COM1","IF NOT ERRORLEVEL 1 GOTO BAD",
        "SET BLASTER=A220 I99 D9 H9 T9",
        "GUSALI /FGUSCHECK > COM1","IF NOT ERRORLEVEL 1 GOTO BAD",
        "SET BLASTER=A220 I5 D1 H5 T6",
        "GUSALI /FGUSALI /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALIDMA /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "ALISCHK /G > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",
        ":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",
        ":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
    ],fixtures=[("HDPMI32I.EXE",host)])
    assert "HDPMI32 now resident" in discovery
    assert "FD0D provider absent" not in discovery
    assert "GUSALI: checking native ALi admission" not in discovery
    assert discovery.count("GUSALI: FD0D readiness refused before trap checks (status=1)")==4
    marker="GUSALI: real ALIASET V86 identity and ABI verified; no native route as expected PASS"
    print(marker,flush=True)
    serial=runner(base,[(busy,"ALIBUSY.JLM"),(guest,"GF1PAIR.COM"),(drop/"GUSPROBE.EXE","GUSPROBE.EXE"),
        (drop/"GUSALI.EXE","GUSALI.EXE"),(drop/"ICHIRQ.DRV","ICH.DRV"),(qpi,"QPIEMU.DLL")],[
        "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD","HDPMI32I -r > COM1",
        "SET BLASTER=A220 I5 D1 H5 T6",
        "GUSALI > COM1","IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALI /I5 /D1 /H5 /T6 /P0 > COM1","IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALI /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSPROBE /FGUSPIO /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
        "IF ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALI /I5 /D1 /H5 /T6 /P0 > COM1","IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALI /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALIDMA /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "JLOAD ALIBUSY.JLM > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALIDMA /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD",
        "GUSALI /FGUSALI /FALINATIVE /I5 /D1 /H5 /T6 /P0 > COM1",
        "IF NOT ERRORLEVEL 1 GOTO BAD","GF1PAIR > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",
        ":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
    ],fixtures=[("HDPMI32I.EXE",host)])
    assert "GUSALI: explicit /FGUSALI required" in serial
    assert serial.count("GUSALI: FD0D provider absent; no SB probe or trap changes")==5
    assert "GUSALI: checking native ALi admission" not in serial
    assert serial.count("GUSALI: FD0D readiness refused before trap checks (status=7)")==2
    assert serial.count("resident shared-DMA mixer armed")==1
    markers=["both voices","left only","both stopped"]
    offsets=[serial.index("GF1PAIR: "+m) for m in markers]
    assert sorted(offsets)==offsets
    evidence=qualify(wav)
    print(evidence,flush=True)
    (base.parent/"GF1PAIR.COM").write_bytes(guest.read_bytes())
    (base.parent/"GF1PAIR.WAV").write_bytes(wav.read_bytes())
    # Separate disposable boot, same tone/readback criteria, but right is
    # physical GF1 slot 31. The packaged GF1PAIR.COM above stays at 0/1.
    highest=Path(tmp)/"GF1HI.COM"
    wav=Path(tmp)/"high.wav"
    subprocess.run(["nasm","-DPAIR_SLOT31=1","-f","bin",
                    str(Path(__file__).with_suffix(".asm")),"-o",str(highest)],check=True)
    high_serial=runner(base,[(highest,"GF1HI.COM"),(drop/"GUSPROBE.EXE","GUSPROBE.EXE"),
        (drop/"ICHIRQ.DRV","ICH.DRV"),(qpi,"QPIEMU.DLL")],[
        "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD","HDPMI32I -r > COM1",
        "SET BLASTER=A220 I5 D1 H5 T6",
        "GUSPROBE /FGUSPIO /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
        "IF ERRORLEVEL 1 GOTO BAD","GF1HI > COM1","IF ERRORLEVEL 1 GOTO BAD",
        "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",
        ":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
    ],fixtures=[("HDPMI32I.EXE",host)])
    assert "resident shared-DMA mixer armed" in high_serial
    offsets=[high_serial.index("GF1PAIR: "+m) for m in markers]
    assert sorted(offsets)==offsets
    high_evidence=qualify(wav).replace("GF1PAIR:", "GF1PIO slots 0/31:", 1)+" PASS"
    print(high_evidence,flush=True)
    (base.parent/"GF1PAIR.TXT").write_text(
        serial+"\n"+evidence+"\n"+discovery+"\n"+marker+"\n"+high_serial+"\n"+high_evidence+"\n")
