#!/bin/sh
# Build only the opt-in standalone providers. No boot profile changes.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
sh crates/ferric-res/build.sh
sh crates/ferric-cb-provider/build.sh
python3 scripts/normalize_pe_timestamp.py out/FRES.JLM out/CARDBUS.JLM
for binary in FRES.JLM CARDBUS.JLM CBSTART.COM CBSTOP.COM; do
    test -s "out/$binary"
    sha256sum "out/$binary"
done
