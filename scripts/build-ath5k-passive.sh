#!/bin/sh
# Isolated hosted build; never installs a boot menu or contacts a target.
set -eu
cd "$(dirname "$0")/.."
output="$PWD/out"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/build/out" "$tmp/package"
tar --exclude=./.git --exclude=./target --exclude=./out -cf - . | tar -xf - -C "$tmp/build"
cp "$output/"*.JLM "$output/"*.COM "$output/WIFIGATE.BAT" "$tmp/build/out/"
(
    cd "$tmp/build"
    FERRIC_RETAINED_BENCH=1 sh crates/ferric-cb-provider/build.sh
    FERRIC_RETAINED_BENCH=1 FERRIC_PASSIVE_BENCH=1 sh crates/ferric-ath-provider/build.sh
    python3 scripts/normalize_pe_timestamp.py out/CARDBUS.JLM out/ATH5K.JLM
    for name in ATH5K.JLM CARDBUS.JLM; do
        if cmp -s "out/$name" "$output/$name"; then
            echo "Passive lab module equals stock: $name" >&2
            exit 1
        fi
    done
    FERRIC_PASSIVE_SMOKE=1 sh scripts/test-ethernet-qemu.sh
    for name in FRES.JLM CARDBUS.JLM ATH5K.JLM FD01CHK.COM CBSTART.COM ATHPROBE.COM ATHMEM.COM ATHBCN.COM; do
        cp "out/$name" "$tmp/package/"
    done
)
cp docs/ath5k-passive-bench.txt "$tmp/package/README.TXT"
python3 - "$tmp/package" "$output/ATH5K-PASSIVE-REVIEW.zip" <<'PY'
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo
import sys
root, dest = map(Path, sys.argv[1:])
expected = {"FRES.JLM", "CARDBUS.JLM", "ATH5K.JLM", "FD01CHK.COM", "CBSTART.COM",
            "ATHPROBE.COM", "ATHMEM.COM", "ATHBCN.COM", "README.TXT"}
assert {p.name for p in root.iterdir()} == expected
payload = {n: (root/n).read_bytes() for n in sorted(expected)}
assert all(payload.values())
payload["BENCH.ID"] = b"FERRIC SS2000M RETAINED PASSIVE BENCH v1\r\n"
payload["SHA256.TXT"] = "".join(f"{sha256(b).hexdigest()}  {n}\r\n"
                                for n, b in payload.items()).encode("ascii")
with ZipFile(dest, "w") as z:
    for n,b in payload.items():
        z.writestr(ZipInfo(n,(1980,1,1,0,0,0)), b, compress_type=ZIP_DEFLATED, compresslevel=9)
with ZipFile(dest) as z:
    assert z.testzip() is None
    assert all(z.read(n)==b for n,b in payload.items())
PY
cp "$tmp/build/out/ethernet-qemu/passive-bench.log" "$output/ath5k-passive-qemu.log"
