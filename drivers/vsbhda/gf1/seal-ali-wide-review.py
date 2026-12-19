"""Seal a review-only delta against the independently pinned #258 archive."""
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import sys
from zipfile import ZipFile, ZIP_DEFLATED

def digest(b):
    return sha256(b).hexdigest()

outer = Path(sys.argv[1]).read_bytes()
assert digest(outer) == "5b3019b0712c162e875949e1fcd0ffd565de1540835b980edc22ac90b60707fd"
with ZipFile(BytesIO(outer)) as z:
    original = z.read("GUS-ALI-COPY-REVIEW.zip")
assert digest(original) == "9a4e8a6fa2ed447d5f2328e53940796be7fe56357c15498397a38a253d981f5c"
with ZipFile(BytesIO(original)) as z:
    assert len(z.namelist()) == len(set(z.namelist()))
    members = {n: z.read(n) for n in z.namelist()}
old = dict(members)
manifest = dict((n, h) for h, n in (line.split() for line in old["SHA256SUMS"].decode().splitlines()))
assert set(manifest) == set(old) - {"SHA256SUMS"}
for n, h in manifest.items():
    assert digest(old[n]) == h
assert b"source_head=ce8e678373859ac0aa20994c7e0a5157be0a1812" in old["NATIVE.TXT"]
for n, prefix in {"FRES.JLM":"0b3ba728","ALIASET.JLM":"f8beafc1","QPIEMU.DLL":"005ed2b7","ALITRACE.COM":"8569bafd"}.items():
    assert manifest[n].startswith(prefix)
    print(f"Preserved {n} SHA256={manifest[n]}")
assert b"5289ec1bab63d82b1ded2ce84be53534c6eca9f1c7d1f3d45f40e7e4d39b1058" in old["HDPMI.TXT"]
check = Path("out/GF1PAIR.TXT").read_text()
assert "500/750Hz stereo overlap=" in check
assert "FD0D readiness refused before trap checks (status=7)" in check
assert "real ALIASET V86 identity and ABI verified; no native route as expected PASS" in check
exe = Path("out/vsbhda/GUSALI.EXE").read_bytes()
assert exe != old["GUSALI.EXE"]
assert all(x in exe for x in (b"/FGUSCHECK", b"/FGUSALI", b"FALINATIVE"))
assert all(x not in exe for x in (b"/FGUSXFER", b"/FGUSAUTO", b"/FGUSIRQ7"))
assert b"/FGUSALI" not in Path("out/vsbhda/VSBHDA.EXE").read_bytes()
bench = os.environ.get("FERRIC_GUS_DOOM_BENCH") == "1"
dma_bench = os.environ.get("FERRIC_GUS_DMA_BENCH") == "1"
assert not (bench and dma_bench)
label = "ATTENDED DOOM SFX BENCH CANDIDATE" if bench else "OFF-MACHINE REVIEW ONLY"
members["GUSALI.EXE"] = exe
members["README.TXT"] = Path("drivers/vsbhda/gf1/ALI-WIDE-REVIEW.txt").read_bytes()
if bench:
    members["README.TXT"] = "GUSALI native ALi wide PIO candidate for vanilla DOOM SFX\r\nATTENDED TEST ONLY: clean Option 2 on the DynaBook SS 2000M.\r\nNo Option 6 installation, boot file changes, or automatic run.\r\nThis is a diagnostic candidate, NOT a DOOM pass or general GUS DMA/IRQ7 support.\r\n\r\nVerify archive/member hashes and extract to a fresh directory. Start from a\r\ncold, clean Option 2 with no resident Ferric core, FD0B/FD0D or sound emulator.\r\nJLOAD packaged FRES.JLM, ALIASET.JLM, QPIEMU.DLL in that order. Stop on error.\r\nVerify HDPMI32I 3.24 per HDPMI.TXT; start it with -r and verify residency.\r\nRun GUSALI /FGUSCHECK. Continue only on:\r\nGUSALI: FD0D passive readiness confirmed; no SB probe or trap changes\r\nSET BLASTER=A220 I5 D1 H5 T6\r\nGUSALI /FGUSALI /FALINATIVE /I5 /D1 /H5 /T6 /P0 /OPL1 /B2 /PS2048 /F48000\r\nStop if admission is refused or the driver does not finish resident startup.\r\nRun GF1PAIR first: hear both tones, then left only, then silence. Stop if not.\r\nSET BLASTER=\r\nSET ULTRASND=240,3,3,7,7\r\nIn the existing DOOM directory, run DOOM.EXE -config DOOMGUS.CFG, using a\r\nseparate copy of DEFAULT.CFG with Gravis UltraSound SFX and music disabled.\r\nDo not overwrite DEFAULT.CFG. Listen in E1M1 and confirm clean exit. Report\r\neffects, silence, pops, or exact fault separately from the GF1PAIR result.\r\nDo not retry a refusal or fault in the same boot. Power off before returning\r\nto your normal profile. No game files or HDPMI executable are included.\r\n\r\nQEMU tested protected-mode GF1 port writes, sample readback, tone and mute\r\nover the emulator backend, not vanilla DOOM or native ALi playback of this\r\ncandidate. Full GUS DMA and protected IRQ7 are still out of scope.\r\n".encode()
if dma_bench:
    assert b"/FGUSALIDMA" in exe and b"/FGUSPM7" not in exe
    client = Path(os.environ["FERRIC_GUS_PM_CLIENT"]).read_bytes()
    assert client[:2] == b"MZ" and b"gf1auto" in client
    members["PMIRQ5.EXE"] = client
    print("PMIRQ5 SHA256", digest(client))
    label = "ATTENDED NATIVE ALI DMA BENCH CANDIDATE"
    members["README.TXT"] = "GUSALI native ALi DMA/IRQ7 bench candidate for DynaBook SS 2000M\r\nOwner-attended clean Option 2 bench only. Not an Option 6 upgrade.\r\nThe new /FGUSALIDMA command is experimental; /FGUSALI stays PIO-only.\r\nQEMU proved bounded DMA up to 8195 bytes and protected IRQ7/EOI on\r\nemulated audio, plus SB IRQ5 afterward. Native tests so far proved\r\nprovider refusal behavior only, not live ALi playback or DOOM.\r\n\r\nVerify archive and manifest, use a fresh directory, and keep boot files\r\nand DEFAULT.CFG unchanged. Cold Option 2: no existing Ferric core,\r\nFD0B/FD0D, SB emulator or other audio stack. JLOAD bundled FRES.JLM,\r\nALIASET.JLM, then QPIEMU.DLL. Verify HDPMI32I 3.24 against HDPMI.TXT,\r\nstart with -r, and verify residency. Run GUSALI /FGUSCHECK first.\r\nRequire FD0D passive readiness confirmed before proceeding.\r\nSET BLASTER=A220 I5 D1 H5 T6\r\nGUSALI /FGUSALIDMA /FALINATIVE /I5 /D1 /H5 /T6 /P0 /OPL1 /B2 /PS2048 /F48000\r\nRequire clean resident startup. Run GF1PAIR and confirm the two tones.\r\nRun PMIRQ5 gf1auto: require all three PMGF1DMA cycles (192,4097,8195)\r\nwith zero mismatches and one additional IRQ7 each, probe=03 and tc=8.\r\nThen PMIRQ5 refill is optional as an SB-only follow-up. Stop on refusal,\r\nwrong counts or any fault; save the exact output and power off.\r\nIf all GUS checks pass, clear BLASTER, set ULTRASND=240,3,3,7,7, then\r\ntry existing local vanilla DOOM with separate GUS effects-only config.\r\nThe DMA cap and modeled interrupts may still cause silence in DOOM.\r\nNo game files, HDPMI executable, boot edits or automatic run included.\r\n".encode()
members["WIDE.TXT"] = (f"{label}\r\nBase artifact 17082150733; workflow run 49977504793\r\n"
                       f"wide_source_head={os.environ['FERRIC_SOURCE_HEAD']}\r\n"
                       f"old_GUSALI={manifest['GUSALI.EXE']}\r\nnew_GUSALI={digest(exe)}\r\n").encode()
members["SHA256SUMS"] = "".join(f"{digest(d)}  {n}\n" for n,d in sorted(members.items()) if n!="SHA256SUMS").encode()
assert {n for n in old if old[n] != members[n]} == {"GUSALI.EXE","README.TXT","SHA256SUMS"}
out = Path("out/gus-ali-wide-review")
out.mkdir(exist_ok=True)
path = out / ("GUS-ALI-DMA-BENCH.zip" if dma_bench else
              "GUS-ALI-DOOM-BENCH.zip" if bench else "GUS-ALI-WIDE-REVIEW.zip")
with ZipFile(path, "w", ZIP_DEFLATED) as z:
    for n,d in sorted(members.items()):
        z.writestr(n,d)
with ZipFile(path) as z:
    assert z.testzip() is None and all(z.read(n)==d for n,d in members.items())
path.with_suffix(".zip.sha256").write_text(f"{digest(path.read_bytes())}  {path.name}\n")
print(label, digest(path.read_bytes()), "GUSALI SHA256", digest(exe))
