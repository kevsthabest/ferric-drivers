#!/bin/sh
# Build the complete standalone Intel packet stack, with no FERRIC.JLM.
set -eu
cd "$(dirname "$0")/.."
sh crates/ferric-res/build.sh
sh crates/ferric-ethernet/build.sh
python3 scripts/normalize_pe_timestamp.py out/FRES.JLM out/I8255X.JLM
sha256sum out/FRES.JLM out/I8255X.JLM out/ETHINIT.COM out/NTEST.COM
