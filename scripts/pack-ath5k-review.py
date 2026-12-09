#!/usr/bin/env python3
"""Pack exact offline-review bytes; this is not an approved hardware image."""
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
DRIVERS = (
    "FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM", "CBSTART.COM",
    "CBSTOP.COM", "CBPROBE.COM", "ATHDIAG.COM", "ATHPROBE.COM", "ATHSTATE.COM", "ATHMEM.COM",
    "ATHCONN.COM", "ATHINIT.COM", "ATHDISC.COM", "ATHSTOP.COM",
)


def pack(out, readme, destination):
    files = {name: (out / name).read_bytes() for name in DRIVERS}
    for name, data in files.items():
        if not data:
            raise ValueError(f"{name} is empty")
    files["README.TXT"] = readme.read_bytes()
    files["SHA256.TXT"] = "".join(
        f"{sha256(data).hexdigest()}  {name}\n"
        for name, data in files.items()
    ).encode("ascii")
    with ZipFile(destination, "w") as archive:
        for name, data in files.items():
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            archive.writestr(info, data, compress_type=ZIP_DEFLATED, compresslevel=9)


if __name__ == "__main__":
    pack(ROOT / "out", ROOT / "docs" / "ath5k-review.txt",
         ROOT / "out" / "ATH5K-OFFLINE-REVIEW.zip")
