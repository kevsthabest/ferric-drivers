#!/usr/bin/env python3
"""Build a copy-only GUSALI review archive from the exact tested CI outputs."""
from hashlib import sha256
import os
from pathlib import Path
from struct import unpack_from
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

out=Path("out")
check=(out/"GF1PAIR.TXT").read_text()
assert "GF1PAIR: 500/750Hz stereo overlap=" in check
assert check.count("GUSALI: FD0D provider absent; no SB probe or trap changes")==4
assert check.count("GUSALI: FD0D readiness refused before trap checks (status=7)")==1
assert "GUSALI: real ALIASET V86 identity and ABI verified; no native route as expected PASS" in check
with ZipFile(out/"ali-native-release/ALI-NATIVE-GAME.zip") as z:
    members={n:z.read(n) for n in ("ALIASET.JLM","FRES.JLM","QPIEMU.DLL","ALITRACE.COM")}
    members["NATIVE.TXT"]=z.read("PROVENANCE.TXT")
    assert (f'source_head={os.environ["FERRIC_SOURCE_HEAD"]}\r\n').encode() in members["NATIVE.TXT"]
members["GUSALI.EXE"]=(out/"vsbhda/GUSALI.EXE").read_bytes()
members["GF1PAIR.COM"]=(out/"GF1PAIR.COM").read_bytes()
b=members["GUSALI.EXE"]
off,=unpack_from("<I",b,0x3c)
assert b[off:off+4]==b"PX\0\0" and b"/FGUSALI" in b and b"FALINATIVE" in b and b"/FGUSCHECK" in b
assert b"/FGUSALI" not in (out/"vsbhda/VSBHDA.EXE").read_bytes()
members["HDPMI.TXT"]=(
    "Reference rehearsal: HX RT 2.24 HDPMI32i.EXE (3.24)\r\n"
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip\r\n"
    "BIN/HDPMI32i.EXE SHA256 5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058\r\n"
    "HDPMI is not bundled. Verify the existing v3.24 executable before use.\r\n").encode()
members["README.TXT"]=Path("drivers/vsbhda/gf1/ALI-COPY-REVIEW.txt").read_text().replace("\n","\r\n").encode()
members["SHA256SUMS"]="".join(f"{sha256(data).hexdigest()}  {name}\n"
                            for name,data in sorted(members.items())).encode()
dest=out/"gus-ali-copy-review"
dest.mkdir(exist_ok=True)
archive=dest/"GUS-ALI-COPY-REVIEW.zip"
with ZipFile(archive,"w") as z:
    for name,data in sorted(members.items()):
        info=ZipInfo(name)
        z.writestr(info,data,compress_type=ZIP_DEFLATED)
with ZipFile(archive) as z:
    assert z.testzip() is None and all(z.read(n)==d for n,d in members.items())
(archive.with_suffix(".zip.sha256")).write_text(f"{sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n")
print(f"GUSALI review ZIP SHA256 {sha256(archive.read_bytes()).hexdigest()}")
