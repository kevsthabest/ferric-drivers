#!/usr/bin/env python3
"""Seal only the verified protected-mode FD0D diagnostic and prerequisites."""
import os
from pathlib import Path
from hashlib import sha256
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

out = Path("out")
source = os.environ["FERRIC_SOURCE_HEAD"]
assert len(source) == 40 and set(source) <= set("0123456789abcdef")
receipt = (out/"GF1PAIR.TXT").read_text()
for marker, count in (
    ("GUSCHK: FD0D provider absent; no SB probe or trap changes", 2),
    ("GUSCHK: FD0D readiness refused before trap checks (status=1)", 2),
    ("GUSCHK: FD0D readiness refused before trap checks (status=7)", 1),
    ("GUSCHK: check-only; arguments refused before FD0D lookup", 1),
):
    assert receipt.count(marker) == count, marker
with ZipFile(out/"ali-native-release/ALI-NATIVE-GAME.zip") as z:
    members = {n: z.read(n) for n in ("FRES.JLM","ALIASET.JLM","QPIEMU.DLL")}
    members["NATIVE.TXT"] = z.read("PROVENANCE.TXT")
assert ("source_head="+source+"\r\n").encode() in members["NATIVE.TXT"]
members["GUSCHK.EXE"] = (out/"vsbhda/GUSCHK.EXE").read_bytes()
b=members["GUSCHK.EXE"]
off=int.from_bytes(b[60:64],"little")
assert b[off:off+4]==b"PX\0\0" and b"GUSCHK: check-only" in b
assert all(flag not in b for flag in (b"/FGUSALI", b"/FGUSCHECK", b"GF1PAIR", b"VSBHDA not installed"))
members["HDPMI.TXT"] = (
    "Pinned HX RT 2.24 HDPMI32i.EXE (3.24), not bundled\r\n"
    "https://github.com/Baron-von-Riedesel/HX/releases/download/v2.24/HXRT224.zip\r\n"
    "BIN/HDPMI32i.EXE SHA256 5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058\r\n"
).encode("ascii")
members["README.TXT"] = (
    "GUS FD0D CHECK ONLY. NOT A GUS LAUNCHER OR AUDIO INSTALLER.\r\n"
    "First obtain owner authorization for copy-only staging. Verify ZIP/member\r\n"
    "hashes on the workstation and after copying to a new unused directory.\r\n"
    "Do not load or execute during staging. No overwrites, boot edits or reboot.\r\n"
    "\r\n"
    "For a separate approved diagnostic only: cold boot the driver-free\r\n"
    "Option 2 JemmEx bench. Stop on an incumbent core/broker/audio provider\r\n"
    "or emulator. With matching files only checksummed from this folder,\r\n"
    "JLOAD FRES.JLM, JLOAD ALIASET.JLM, then JLOAD QPIEMU.DLL. Stop on error.\r\n"
    "Load the verified HX HDPMI32i 3.24 with -r; do not use 3.20.\r\n"
    "Run GUSCHK with no arguments, capture its output, and stop. Even a ready\r\n"
    "result authorizes no audio run. The diagnostic does not write to an SB\r\n"
    "DSP or install I/O traps, promote a grant, acquire a lease or stay resident.\r\n"
    "No GUSALI, GF1PAIR, VSBHDA, audio preview or game runs are in scope.\r\n"
    "Leave boot profiles unchanged. On any unexpected status, no retries or\r\n"
    "probing around it; preserve a photo and cold power off before normal boot.\r\n"
).encode("ascii")
def digest(data):
    return sha256(data).hexdigest()
members["SHA256SUMS"]="".join(f"{digest(data)}  {name}\r\n"
                            for name,data in sorted(members.items())).encode()
target=out/"gus-check-only"
target.mkdir(exist_ok=False)
archive=target/"GUSCHK-REVIEW.zip"
with ZipFile(archive,"w") as z:
    for name,data in sorted(members.items()):
        z.writestr(ZipInfo(name),data,compress_type=ZIP_DEFLATED)
with ZipFile(archive) as z:
    assert z.testzip() is None and set(z.namelist())==set(members)
    assert all(z.read(n)==d for n,d in members.items())
(archive.with_suffix(".zip.sha256")).write_text(f"{digest(archive.read_bytes())}  {archive.name}\n")
print(f"GUSCHK review ZIP SHA256 {digest(archive.read_bytes())}")
