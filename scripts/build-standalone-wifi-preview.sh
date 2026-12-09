#!/bin/sh
# Offline, opt-in standalone build. No core build or writes to installed DOS.
set -eu
cd "$(dirname "$0")/.."
root="$PWD"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir "$tmp/src" "$tmp/stage"
tar --exclude=./.git --exclude=./target --exclude=./out -cf - . |
    tar -xf - -C "$tmp/src"
cd "$tmp/src"
export FERRIC_RETAINED_BENCH=1 FERRIC_CONNECT_CHECKPOINTS=1 FERRIC_AUTO_BEACON=1
export FERRIC_PACKET_BENCH=1 FERRIC_PACKET_TELEMETRY=1 FERRIC_RECONNECT_BENCH=1
export FERRIC_PREP_ONLY=0
sh crates/ferric-res/build.sh
sh crates/ferric-cb-provider/build.sh
sh crates/ferric-ath-provider/build.sh
nasm -f bin -o out/FD01CHK.COM crates/cbprobe/asm/fd01chk.asm
python3 scripts/check_asm_purity.py crates/cbprobe/asm/fd01chk.asm
python3 scripts/normalize_pe_timestamp.py out/FRES.JLM out/CARDBUS.JLM out/ATH5K.JLM
for f in FRES.JLM CARDBUS.JLM ATH5K.JLM FD01CHK.COM CBSTART.COM ATHMEM.COM \
    ATHPROBE.COM ATHCONN.COM ATHSTATE.COM ATHINIT.COM ATHPKT.COM ATHNET.COM ATHDISC.COM ATHJOIN.COM; do
    cp "out/$f" "$tmp/stage/$f"
done
printf '%s  %s\n' 0b411acb0c3d3e2fe7b078024fe70b18ea416c95f99851960d88bb27ac827394 out/ATHCONN.COM | sha256sum -c -
python3 scripts/pack-ath5k-local-bench.py "$tmp/stage" "$tmp/ATH5K-RECONNECT-REVIEW.zip" reconnect
mkdir -p "$root/out/standalone-wifi-preview"
cp "$tmp/ATH5K-RECONNECT-REVIEW.zip" "$root/out/standalone-wifi-preview/"
sha256sum "$root/out/standalone-wifi-preview/ATH5K-RECONNECT-REVIEW.zip"
