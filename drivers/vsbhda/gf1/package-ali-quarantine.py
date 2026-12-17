#!/usr/bin/env python3
"""Wrap the exact #252 archive for copy-only quarantine. Never unpack on DOS."""
import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

OUTER_SHA = "c41f243032f942757185e84fc03e86b02f6dcf98cb1c197f4ecb0722a309acd9"
INNER_SHA = "2eea53b7ea83a70d57b2547d7530d8a666dc985063f8416bef100847f80bf5ea"
INNER = "GUS-ALI-COPY-REVIEW.zip"
HEAD = b"04c649732295fccda6b148ae817b0aca1dce2519"
EXPECTED = {
    "ALIASET.JLM", "FRES.JLM", "QPIEMU.DLL", "ALITRACE.COM", "NATIVE.TXT",
    "GUSALI.EXE", "GF1PAIR.COM", "HDPMI.TXT", "README.TXT", "SHA256SUMS",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return sha256(data).hexdigest()


def checked_archive(path):
    raw = path.read_bytes()
    require(digest(raw) == OUTER_SHA, "Actions artifact SHA-256 mismatch")
    with ZipFile(BytesIO(raw)) as z:
        require(sorted(z.namelist()) == sorted([INNER, INNER + ".sha256"]),
                "unexpected outer artifact members")
        inner = z.read(INNER)
        require(z.read(INNER + ".sha256").split() ==
                [INNER_SHA.encode(), INNER.encode()], "published checksum mismatch")
    require(digest(inner) == INNER_SHA, "inner review ZIP SHA-256 mismatch")
    with ZipFile(BytesIO(inner)) as z:
        require(len(z.namelist()) == len(EXPECTED) and
                set(z.namelist()) == EXPECTED and z.testzip() is None,
                "unexpected or damaged review members")
        lines = [line.split("  ", 1) for line in z.read("SHA256SUMS").decode().splitlines()]
        require(len(lines) == len(EXPECTED) - 1 and len(dict((n, h) for h, n in lines))
                == len(lines), "unexpected or duplicate manifest entries")
        manifest = {n: h for h, n in lines}
        require(manifest.keys() == EXPECTED - {"SHA256SUMS"}, "missing manifest entries")
        for name, wanted in manifest.items():
            require(digest(z.read(name)) == wanted, f"bad member: {name}")
        require(b"source_head=" + HEAD + b"\r\n" in z.read("NATIVE.TXT"),
                "unexpected native provenance")
        require(b"OFF-MACHINE REVIEW ONLY. HOLD FOR HARDWARE" in z.read("README.TXT"),
                "missing original hardware hold")
    return inner


def main():
    parse = argparse.ArgumentParser(description=__doc__)
    parse.add_argument("actions_zip", type=Path)
    parse.add_argument("new_output_directory", type=Path)
    args = parse.parse_args()
    inner = checked_archive(args.actions_zip)
    out = args.new_output_directory
    # Refuse reuse; do not overwrite a previous quarantine.
    out.mkdir()
    payload = {
        "GUS252.ZIP": inner,
        "HOLD.TXT": (
            "COPY ONLY INTO A NEW QUARANTINE DIRECTORY. DO NOT EXTRACT OR EXECUTE.\r\n"
            "Prior owner approval is required before any DynaBook copy. No boot changes,\r\n"
            "overwrites, loading, port probing, or reboot. Copy only these three files,\r\n"
            "verify hashes after transfer, and report receipt. A copy is not an install.\r\n"
            "The exact #252 inner archive remains OFF-MACHINE REVIEW ONLY. Its original\r\n"
            "README and hardware hold are unchanged. Native execution requires a separate\r\n"
            "release decision, a verified cold driver-free Option 2 bench, and explicit\r\n"
            "owner approval. Do not use this quarantine as a test directory.\r\n"
            "Source: ferric-drivers PR #252 / run 49929701970 / artifact 17060945660.\r\n"
        ).encode("ascii"),
    }
    payload["SHA256.TXT"] = "".join(f"{digest(b)}  {n}\r\n" for n, b in
                                    sorted(payload.items())).encode("ascii")
    for name, data in payload.items():
        (out / name).write_bytes(data)
        require((out / name).read_bytes() == data, f"output readback mismatch: {name}")
        print(f"{digest(data)}  {name}")


if __name__ == "__main__":
    main()
