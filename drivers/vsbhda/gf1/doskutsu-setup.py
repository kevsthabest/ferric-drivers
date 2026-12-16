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
import json
import socket
import struct
import threading
import time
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


release="https://github.com/ecliptik/doskutsu/releases/download/v1.7.0/doskutsu-1.7.0.zip"
digest="e2afb78be5d7bca0d07653fdad0761f63124f8f5c20a9044f80417b257475fbd"
def stage_extra(dir):
    # Download-only upstream release; do not bundle, artifact, or commit its binary.
    payload=subprocess.check_output(["curl","--proto","=https","--proto-redir","=https",
                                     "-fLsS","--retry","3","--max-time","90",release])
    assert hashlib.sha256(payload).hexdigest()==digest
    with zipfile.ZipFile(io.BytesIO(payload)) as z:
        files=[name for name in z.namelist() if Path(name).name.upper()=="SETUP.EXE"]
        assert len(files)==1,files
        exe=z.read(files[0])
    print(f"DOSKUTSU: official SETUP SHA256={hashlib.sha256(exe).hexdigest()} bytes={len(exe)}",flush=True)
    medium=dir/"setup.img"
    # An official 2.17 MiB DJGPP executable can take tens of seconds to load
    # from emulated floppy. Put test-only content on a partitioned C: disk.
    sectors=65536
    start=2048
    mbr=bytearray(512)
    struct.pack_into("<B3sB3sII",mbr,446,0,b"\x00\x02\x00",
                     0x06,b"\xfe\xff\xff",start,sectors-start)
    mbr[510:512]=b"\x55\xaa"
    with medium.open("wb") as f:
        f.write(mbr)
        f.truncate(sectors*512)
    part=f"{medium}@@{start*512}"
    subprocess.run(["mformat","-i",part,"-T",str(sectors-start),"-h","16","-s","63","::"],check=True)
    guest=dir/"SETUP.EXE"
    guest.write_bytes(exe)
    cfg=dir/"DOSKUTSU.CFG"
    cfg.write_bytes(b"AUDIO_BACKEND=gus\r\nSFX_DEVICE=gus\r\nGUS_VOICES=14\r\nGUS_HIFI=0\r\n")
    subprocess.run(["mcopy","-i",part,str(guest),str(cfg),"::"],check=True)
    return medium

def keys(qmp,log):
    deadline=time.monotonic()+25
    while time.monotonic()<deadline:
        if qmp.exists() and log.exists() and b"DOSKUTSU-SETUP-START" in log.read_bytes():
            break
        time.sleep(.1)
    else:
        raise RuntimeError("SETUP start marker or QMP socket unavailable")
    s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
    s.settimeout(8)
    s.connect(str(qmp))
    with s,s.makefile("rwb") as f:
        assert "QMP" in json.loads(f.readline())
        def cmd(command,args=None):
            item={"execute":command}
            if args is not None:
                item["arguments"]=args
            f.write(json.dumps(item).encode()+b"\r\n")
            f.flush()
            while True:
                obj=json.loads(f.readline())
                if "return" in obj:
                    return obj["return"]
                if "error" in obj:
                    raise RuntimeError(obj["error"])
        cmd("qmp_capabilities")
        def key(k):
            cmd("send-key",{"keys":[{"type":"qcode","data":k}],"hold-time":22})
            time.sleep(.30)
        def screen():
            dump=qmp.with_suffix(".vram")
            cmd("pmemsave",{"val":0xb8000,"size":4000,"filename":str(dump)})
            raw=dump.read_bytes()[::2].decode("cp437","replace")
            return "\n".join(raw[i:i+80].strip() for i in range(0,len(raw),80) if raw[i:i+80].strip())
        def wait_text(fragment, seconds=20):
            until=time.monotonic()+seconds
            while time.monotonic()<until:
                txt=screen()
                if fragment.lower() in txt.lower(): return
                time.sleep(.35)
            raise RuntimeError(f"screen never showed {fragment!r}: {screen()!r}")
        def select(help_text):
            key("home")
            for direction in ("down","up"):
                for _ in range(11):
                    if help_text.lower() in screen().lower():
                        key("ret")
                        return
                    key(direction)
            raise RuntimeError(f"could not highlight {help_text!r}: {screen()!r}")
        wait_text("Auto-detect best settings")
        select("Setup sound card, music, sound effects and volume")
        wait_text("Test sound effects")
        select("Play a test sound effect to check the audio")
        # The answer popup is the final observation. No need to answer a
        # subjective prompt or to drive unrelated save/quit UI.
        until=time.monotonic()+12
        while time.monotonic()<until:
            txt=screen()
            if "Did you hear the sound effect?" in txt or "Could not play the test" in txt:
                return txt
            time.sleep(.35)
        raise RuntimeError(f"setup did not finish audio test: {screen()!r}")

def energy(path):
    if not path.exists():
        return 0,0,0,0
    try:
        with wave.open(str(path),"rb") as src:
            assert src.getsampwidth()==2
            rate,chans=src.getframerate(),src.getnchannels()
            pcm=array("h",src.readframes(src.getnframes()))
    except wave.Error:
        return 0,0,0,0
    if sys.byteorder!="little": pcm.byteswap()
    active=sum(abs(x)>200 for x in pcm)
    peak=max((abs(x) for x in pcm),default=0)
    left=pcm[::chans]
    first=next((i for i,x in enumerate(left) if abs(x)>200),None)
    if first is None or len(left)-first<4096:
        return active,peak,0,0
    chunk=left[first:first+4096]
    avg=sum(chunk)/len(chunk)
    v=[x-avg for x in chunk]
    total=sum(x*x for x in v)
    def power(hz):
        omega=2*pi*hz/rate
        a=sum(x*cos(omega*i) for i,x in enumerate(v))
        b=sum(x*sin(omega*i) for i,x in enumerate(v))
        return 2*(a*a+b*b)/(len(v)*total)
    hz=max(range(810,951,2),key=power)
    return active,peak,hz,power(hz)

with tempfile.TemporaryDirectory(prefix="doskutsu-setup-") as tmp:
    tmp=Path(tmp)
    base_media=stage_extra(tmp)
    for control in (True,False):
        name="REF" if control else "FERRIC"
        wav=tmp/(name+".wav")
        qmp=tmp/(name+".qmp")
        medium=tmp/(name+".img")
        medium.write_bytes(base_media.read_bytes())
        input_errors=[]
        witnessed=[]
        def launch(command,*args,**kwargs):
            command=list(command)
            assert command[0]=="qemu-system-i386"
            command[command.index("-m")+1]="256"
            serial_path=Path(command[command.index("-serial")+1].split(":",1)[1])
            def drive():
                try:
                    witness=keys(qmp,serial_path)
                    witnessed.append(witness)
                    print(f"DOSKUTSU: {name} test popup reached",flush=True)
                    time.sleep(.5)
                    if proc.poll() is None: proc.terminate()
                except (OSError,ValueError,RuntimeError,AssertionError) as exc:
                    input_errors.append(str(exc))
            devices=["-device","gus,audiodev=st"] if control else ["-device","AC97,audiodev=st"]
            proc=subprocess.Popen(command+["-qmp",f"unix:{qmp},server=on,wait=off",
                "-drive",f"file={medium},format=raw,if=ide,index=0",
                "-audiodev",f"wav,id=st,path={wav}"]+devices,*args,**kwargs)
            threading.Thread(target=drive,daemon=True).start()
            return proc
        orig=smoke["run"]
        runner=types.FunctionType(orig.__code__,{**orig.__globals__,
            "subprocess":types.SimpleNamespace(Popen=launch,run=subprocess.run,DEVNULL=subprocess.DEVNULL,
                                                TimeoutExpired=subprocess.TimeoutExpired)},
            argdefs=orig.__defaults__)
        commands=["HDPMI32I -r > COM1"] if control else [
            "JLOAD QPIEMU.DLL > COM1","IF ERRORLEVEL 1 GOTO BAD","HDPMI32I -r > COM1",
            "SET BLASTER=A220 I5 D1 H5 T6",
            "GUSPROBE /FGUSPIO /I5 /D1 /H5 /T6 /P0 /F48000 /B2 /PS2048 > COM1",
            "IF ERRORLEVEL 1 GOTO BAD"]
        files=[] if control else [(drop/"GUSPROBE.EXE","GUSPROBE.EXE"),(drop/"GUSSTAT.COM","GUSSTAT.COM"),
                                   (drop/"ICHIRQ.DRV","ICH.DRV"),(qpi,"QPIEMU.DLL")]
        try:
            serial=runner(base,files,commands+[
            "SET ULTRASND=240,3,3,7,7","SET ULTRADIR=C:\\ULTRASND","C:",
            "ECHO DOSKUTSU-SETUP-START > COM1","SETUP.EXE",
            "TYPE LOGS\\SETUPDBG.LOG > COM1",
            *([] if control else ["A:\\GUSSTAT.COM > COM1"]),
            "ECHO ALIAUD-SMOKE-PASS > COM1","GOTO DONE",":BAD","ECHO ALIAUD-SMOKE-FAIL > COM1",
            ":DONE","ECHO ALIAUD-SMOKE-DONE > COM1"
            ],fixtures=[("HDPMI32I.EXE",host)])
        except SystemExit:
            if not witnessed:
                print(f"DOSKUTSU: {name} visual driver errors={input_errors}",flush=True)
                raise
            serial=""
        assert witnessed and not input_errors,input_errors
        trace=subprocess.run(["mtype","-i",f"{medium}@@1048576","::/LOGS/SETUPDBG.LOG"],
                             capture_output=True,text=True)
        assert trace.returncode==0,trace.stderr
        serial+=trace.stdout+"\\n"+witnessed[0]
        print(trace.stdout,flush=True)
        assert "gus pcm: ENTER" in serial and "gus sfx: real Polar Star unavailable" in serial
        active,peak,hz,coherence=energy(wav)
        receipt=f"WAV active samples={active} peak={peak} hertz={hz} tone fraction={coherence:.2f}"
        print(f"DOSKUTSU: {name} builtin Gravis SFX {receipt}",flush=True)
        assert active>2000 and 862<=hz<=902 and coherence>.25, "expected upstream Gravis blip missing"
        if control:
            ref_active=active
        else:
            assert ref_active*.85 <= active <= ref_active*1.15, "candidate blip duration differs from reference"
        (base.parent/f"DOSKUTSU-{name}.TXT").write_text(serial+"\n"+receipt+"\n")
