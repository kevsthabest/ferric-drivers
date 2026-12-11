"""Seal only the reviewed DOS recovery bundle; never include configuration or seed."""
from hashlib import sha256
import os
from pathlib import Path
import re
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "out"
MODE = os.environ.get("RECOVERY_REVIEW_MODE", "attended")
if MODE not in ("attended","auto"):
    raise ValueError("unknown recovery review mode")
DEST = OUT / (MODE + "-recovery-review")
CLIENT = "ATHRECOV.COM" if MODE == "attended" else "ATHAUTO.COM"
FILES = (
    "FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM",
    "CBSTART.COM", "ATHMEM.COM", "ATHPROBE.COM", "ATHCONN.COM", "ATHSTATE.COM",
    "ATHINIT.COM", "ATHPKT.COM", CLIENT,
)

def pin(name, pattern):
    s = os.environ[name]
    if re.fullmatch(pattern, s) is None:
        raise ValueError(f"invalid {name}")
    return s

def digest(data):
    return sha256(data).hexdigest()

def main():
    members = {name: (OUT / name).read_bytes() for name in FILES}
    if any(not payload for payload in members.values()):
        raise ValueError("empty reviewed binary")
    members["README.TXT"] = (ROOT / f"docs/ath5k-{MODE}-recovery.txt").read_text().replace("\n", "\r\n").encode("ascii")
    lines = [
        "scope=attended-only-no-hardware-pass" if MODE=="attended" else "scope=automatic-foreground-bounded-no-hardware-pass",
        f"source_head={pin('SOURCE_HEAD', '[0-9a-f]{40}')}",
        f"built_commit={pin('GITHUB_SHA', '[0-9a-f]{40}')}",
        f"ci_run={pin('GITHUB_RUN_ID', '[0-9]+')}",
        f"ci_run_attempt={pin('GITHUB_RUN_ATTEMPT', '[0-9]+')}",
    ]
    members["PROVENANCE.TXT"] = ("\r\n".join(lines) + "\r\n").encode("ascii")
    members["SHA256SUMS"] = "".join(f"{digest(payload)}  {name}\n" for name, payload in
                                    sorted(members.items())).encode("ascii")
    DEST.mkdir(parents=True, exist_ok=True)
    archive = DEST / f"ATH5K-{MODE.upper()}-RECOVERY-REVIEW.zip"
    with ZipFile(archive, "w") as z:
        for name, payload in sorted(members.items()):
            obj = ZipInfo(name, (1980,1,1,0,0,0))
            obj.compress_type = ZIP_DEFLATED
            z.writestr(obj, payload)
    with ZipFile(archive) as z:
        if z.namelist() != sorted(members) or any(z.read(name) != payload for name,payload in members.items()):
            raise RuntimeError("sealed ZIP mismatch")
    line = f"{digest(archive.read_bytes())}  {archive.name}\n"
    (DEST / (archive.name + ".sha256")).write_text(line, encoding="ascii")
    print(line.rstrip())
    print(members["SHA256SUMS"].decode("ascii"), end="")

if __name__ == "__main__":
    main()
