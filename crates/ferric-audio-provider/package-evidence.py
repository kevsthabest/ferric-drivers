#!/usr/bin/env python3
"""Seal only the read-only route observation files, after DOS verification."""
import hashlib
import os
import re
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

source = Path("out/ali-evidence")
out = Path("out/ali-evidence-release")
out.mkdir(parents=True, exist_ok=True)
head = os.environ["FERRIC_SOURCE_HEAD"]
built = os.environ["GITHUB_SHA"]
run = os.environ["GITHUB_RUN_ID"]
attempt = os.environ["GITHUB_RUN_ATTEMPT"]
if not all(re.fullmatch(r"[0-9a-f]{40}", sha) for sha in (head, built)):
    raise SystemExit("Evidence package needs exact source and build commits")
if not run.isdecimal() or not attempt.isdecimal():
    raise SystemExit("Evidence package needs a hosted CI run and attempt")

members = {name: (source / name).read_bytes() for name in ("ALIEVID.JLM", "ALISCHK.COM")}
if (b"ALIEVID " not in members["ALIEVID.JLM"] or b"ALIASET " in members["ALIEVID.JLM"]
        or b"ALISCHK: BAR0=" not in members["ALISCHK.COM"]):
    raise SystemExit("Unexpected provider or observation client")
members["PROVENANCE.TXT"] = (
    "mode=read-only-route-observation; setup/playback refused\n"
    f"source_head={head}\nbuild_commit={built}\n"
    f"workflow_run={run}\nworkflow_attempt={attempt}\n"
    "abi=FD0D:0102 (ALIEVID only)\n"
).encode("ascii")
members["SHA256SUMS"] = "".join(
    f"{hashlib.sha256(blob).hexdigest()}  {name}\n" for name, blob in members.items()
).encode("ascii")
archive = out / "ALIEVID-ROUTE.zip"
with ZipFile(archive, "w", compression=ZIP_DEFLATED) as zip_file:
    for name, blob in sorted(members.items()):
        info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.external_attr = 0o100644 << 16
        zip_file.writestr(info, blob, compress_type=ZIP_DEFLATED)
digest = hashlib.sha256(archive.read_bytes()).hexdigest()
(out / "ALIEVID-ROUTE.zip.sha256").write_text(
    f"{digest}  {archive.name}\n", encoding="ascii"
)
print(f"{digest}  {archive.name}")
