#!/bin/sh
# Hosted/emulated diagnostic package only. Never stage on physical hardware.
set -eu
cd "$(dirname "$0")/.."
output="$PWD/out"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/build/out" "$tmp/package"
tar --exclude=./.git --exclude=./target --exclude=./out -cf - . | tar -xf - -C "$tmp/build"
cp "$output/"*.JLM "$output/"*.COM "$tmp/build/out/"
(
    cd "$tmp/build"
    FERRIC_RETAINED_BENCH=0 FERRIC_PREP_ONLY=1 sh crates/ferric-ath-provider/build.sh
    python3 scripts/normalize_pe_timestamp.py out/ATH5K.JLM
    if cmp -s out/ATH5K.JLM "$output/ATH5K.JLM"; then
        echo "Prepare-only resident must not equal stock" >&2
        exit 1
    fi
    cmp out/CARDBUS.JLM "$output/CARDBUS.JLM"
    FERRIC_PREP_ONLY_SMOKE=1 sh scripts/test-ethernet-qemu.sh
    for name in FRES.JLM CARDBUS.JLM ATH5K.JLM FD01CHK.COM CBSTART.COM ATHPROBE.COM ATHMEM.COM ATHPREP.COM; do
        cp "out/$name" "$tmp/package/"
    done
)
cp docs/ath5k-prepare-only.txt "$tmp/package/README.TXT"
python3 - "$tmp/package" "$output/ATH5K-PREPARE-ONLY-REVIEW.zip" <<'PY'
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import sys
root, dest = map(Path, sys.argv[1:])
expected = {"FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM", "CBSTART.COM",
            "ATHPROBE.COM", "ATHMEM.COM", "ATHPREP.COM", "README.TXT"}
assert set(p.name for p in root.iterdir()) == expected
payload = {name: (root / name).read_bytes() for name in sorted(expected)}
assert all(payload.values())
with ZipFile(dest, "w", compression=ZIP_DEFLATED) as out:
    for name, content in payload.items():
        out.writestr(name, content)
    out.writestr("SHA256.TXT", "".join(f"{sha256(b).hexdigest()}  {n}\r\n" for n, b in payload.items()))
with ZipFile(dest) as z:
    assert z.testzip() is None
    assert all(z.read(n) == b for n, b in payload.items())
PY
cp "$tmp/build/out/ethernet-qemu/prepare-only.log" "$output/ath5k-prepare-only-qemu.log"
