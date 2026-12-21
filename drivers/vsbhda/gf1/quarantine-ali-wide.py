"""Copy-only envelope and cold FreeCOM refusal smoke. No driver extraction on target."""
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import runpy
import sys
from zipfile import ZIP_DEFLATED, ZipFile

def sha(x):
    return sha256(x).hexdigest()

old = Path(sys.argv[1]).read_bytes()
assert sha(old) == "f73252f0dd7c06812e1d0f02b3110a19fd8d2daf29932a8fbde6b024e56542dc"
with ZipFile(BytesIO(old)) as z:
    review = z.read("GUS-ALI-WIDE-REVIEW.zip")
assert sha(review) == "fb418d4a7b77fb9d2e0877490efaaa28e812c96424a0cacdd478bce4675d270e"
with ZipFile(BytesIO(review)) as z:
    assert len(z.namelist()) == len(set(z.namelist()))
    source = z.read("WIDE.TXT")
    assert b"wide_source_head=88a39fa476bd75c30fcbc3fc70075eba554ce250" in source
    assert b"OFF-MACHINE REVIEW ONLY" in z.read("README.TXT")
    assert sha(z.read("GUSALI.EXE")) == "e7cf03949c6b8627bfdd18f3c4d686d356ec94c0918906792c27ba3c2e119913"
    manifest = {n:h for h,n in (x.split() for x in z.read("SHA256SUMS").decode().splitlines())}
    assert set(manifest) == set(z.namelist()) - {"SHA256SUMS"}
    assert all(sha(z.read(n))==h for n,h in manifest.items())

root = Path(__file__).resolve().parents[3]
batch = Path(__file__).with_name("GUSTEST.BAT").read_text().replace("\n","\r\n").encode("ascii")
smoke = runpy.run_path(str(root/"crates/ferric-audio-provider/qemu-smoke.py"))
log = smoke["run"](Path(sys.argv[2]), [], [
    "CALL GUSTEST.BAT GAME", "TYPE HOLD.LOG > COM1", "IF EXIST RUN.LCK GOTO BAD",
    "CALL GUSTEST.BAT PAIR", "TYPE HOLD.LOG > COM1", "IF EXIST RUN.LCK GOTO BAD",
    "ECHO fixture > OWNER.OK", "CALL GUSTEST.BAT CHECK", "TYPE HOLD.LOG > COM1",
    "CALL GUSTEST.BAT GAMEON", "TYPE HOLD.LOG > COM1", "CALL GUSTEST.BAT GAMEOFF", "TYPE HOLD.LOG > COM1",
    "IF EXIST RUN.LCK GOTO BAD",
    "ECHO ALIAUD-SMOKE-PASS > COM1", "GOTO END", ":BAD",
    "ECHO ALIAUD-SMOKE-FAIL > COM1", ":END", "ECHO ALIAUD-SMOKE-DONE > COM1",
], fixtures=[("GUSTEST.BAT",batch)])
assert [line.strip() for line in log.splitlines() if line.startswith("HOLD:")] == [
    "HOLD: GAME", "HOLD: PAIR", "HOLD: CHECK", "HOLD: GAMEON", "HOLD: GAMEOFF"
]
assert "loaded successfully" not in log
print("FreeCOM PASS: unsupported GAME, absent owner gate, absent prerequisites all stop before launch")
notes = Path(__file__).with_name("ALI-QUARANTINE.txt").read_bytes()
path = Path(sys.argv[3])
nested = BytesIO()
with ZipFile(nested,"w",ZIP_DEFLATED) as z:
    z.writestr("GUSTEST.BAT",batch)
with ZipFile(path,"w",ZIP_DEFLATED) as z:
    z.writestr("REVIEW.ZIP",review)
    z.writestr("TESTPLAN.ZIP",nested.getvalue())
    z.writestr("HOLD.TXT",notes)
    z.writestr("SHA256.TXT",f"{sha(review)}  REVIEW.ZIP\n{sha(nested.getvalue())}  TESTPLAN.ZIP\n{sha(notes)}  HOLD.TXT\n")
with ZipFile(path) as z:
    assert z.testzip() is None and set(z.namelist())=={"REVIEW.ZIP","TESTPLAN.ZIP","HOLD.TXT","SHA256.TXT"}
    assert z.read("REVIEW.ZIP")==review
print(f"QUARANTINE SHA256 {sha(path.read_bytes())}")
