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


def pack(stage: Path, readme: Path, output: Path) -> None:
    files = {name: (stage / name).read_bytes() for name in NAMES}
    if any(not data for data in files.values()):
        raise ValueError("empty candidate payload")
    files["BENCH.ID"] = b"FERRIC SS2000M RETAINED LOCAL BENCH v1\r\n"
    files["README.TXT"] = readme.read_text().replace("\n", "\r\n").encode("ascii")
    files["SHA256.TXT"] = "".join(
        f"{sha256(data).hexdigest()}  {name}\r\n" for name, data in files.items()
    ).encode("ascii")
    with ZipFile(output, "w") as z:
        for name, data in files.items():
            z.writestr(ZipInfo(name, (1980, 1, 1, 0, 0, 0)), data,
                       compress_type=ZIP_DEFLATED, compresslevel=9)


if __name__ == "__main__":
    pack(Path(sys.argv[1]), Path(__file__).resolve().parents[1] / "docs" / "ath5k-local-bench.txt",
         Path(sys.argv[2]))
