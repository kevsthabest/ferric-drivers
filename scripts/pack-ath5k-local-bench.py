#!/usr/bin/env python3
"""Fixed build artifact, never a boot-menu installer."""
from hashlib import sha256
from pathlib import Path
import sys
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

NAMES = (
    "FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM", "CBPROBE.COM",
    "CBSTART.COM", "ATHMEM.COM", "ATHSTATE.COM", "ATHDIAG.COM", "ATHPROBE.COM", "ATHCONN.COM",
    "ATHINIT.COM", "ATHDISC.COM",
)


CHECKPOINT_NAMES = ("FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM",
                    "CBSTART.COM", "ATHMEM.COM", "ATHPROBE.COM", "ATHCONN.COM")


def pack(stage: Path, readme: Path, output: Path, *, checkpoints: bool = False, auto_beacon: bool = False) -> None:
    checkpoints = checkpoints or auto_beacon
    names = CHECKPOINT_NAMES if checkpoints else NAMES
    if checkpoints and {p.name for p in stage.iterdir()} != set(names):
        raise ValueError("checkpoint package staging differs from allowlist")
    files = {name: (stage / name).read_bytes() for name in names}
    if any(not data for data in files.values()):
        raise ValueError("empty candidate payload")
    files["BENCH.ID"] = (b"FERRIC SS2000M RETAINED AUTO BEACON v1\r\n" if auto_beacon else
                         b"FERRIC SS2000M RETAINED CONNECT CHECKPOINTS v7\r\n" if checkpoints
                         else b"FERRIC SS2000M RETAINED LOCAL BENCH v1\r\n")
    files["README.TXT"] = readme.read_text().replace("\n", "\r\n").encode("ascii")
    files["SHA256.TXT"] = "".join(
        f"{sha256(data).hexdigest()}  {name}\r\n" for name, data in files.items()
    ).encode("ascii")
    with ZipFile(output, "w") as z:
        for name, data in files.items():
            z.writestr(ZipInfo(name, (1980, 1, 1, 0, 0, 0)), data,
                       compress_type=ZIP_DEFLATED, compresslevel=9)


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] not in ("checkpoints", "auto-beacon")):
        raise SystemExit("expected STAGE OUTPUT [checkpoints|auto-beacon]")
    checkpoints = len(sys.argv) == 4
    auto_beacon = checkpoints and sys.argv[3] == "auto-beacon"
    readme = ("ath5k-auto-beacon.txt" if auto_beacon else
              "ath5k-connect-checkpoints.txt" if checkpoints else "ath5k-local-bench.txt")
    pack(Path(sys.argv[1]), Path(__file__).resolve().parents[1] / "docs" / readme,
         Path(sys.argv[2]), checkpoints=checkpoints, auto_beacon=auto_beacon)
