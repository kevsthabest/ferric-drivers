#!/bin/sh
# Opt-in, offline build. Does not build or change the integrated core.
set -eu
cd "$(dirname "$0")/.."
root="$PWD"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir "$tmp/src"
tar --exclude=./.git --exclude=./target --exclude=./out -cf - . |
    tar -xf - -C "$tmp/src"
cd "$tmp/src"
build_lib() {
    rustc --edition 2024 --crate-type rlib --crate-name "$1" "$2" -o "$tmp/lib$1.rlib"
}
build_lib ferric_i8255x crates/ferric-i8255x/src/lib.rs
build_lib ferric_hw crates/ferric-hw/src/lib.rs
rustc --edition 2024 --test --crate-name ferric_i8255x crates/ferric-i8255x/src/lib.rs -o "$tmp/i8255x-tests"
"$tmp/i8255x-tests"
rustc --edition 2024 --test --crate-name ferric_ethernet --cfg 'feature="ethernet-only"' \
    --extern "ferric_hw=$tmp/libferric_hw.rlib" --extern "ferric_i8255x=$tmp/libferric_i8255x.rlib" \
    crates/ferric-ethernet/src/lib.rs -o "$tmp/ethernet-tests"
"$tmp/ethernet-tests"
sh crates/ferric-res/build.sh
sh crates/ferric-ethernet/build.sh
nasm -f bin -o out/FD01CHK.COM crates/cbprobe/asm/fd01chk.asm
nasm -f bin -o out/NTEST.COM crates/gate1-svc/asm/ntest.asm
python3 scripts/check_asm_purity.py crates/cbprobe/asm/fd01chk.asm crates/gate1-svc/asm/ntest.asm
python3 scripts/normalize_pe_timestamp.py out/FRES.JLM out/I8255X.JLM
case "${1:-}" in
    "") ;;
    --qemu) sh scripts/test-standalone-ethernet-qemu.sh ;;
    *) echo "Usage: $0 [--qemu]" >&2; exit 2 ;;
esac
dest="$root/out/standalone-ethernet-preview"
mkdir -p "$root/out"
mkdir "$dest"
cp docs/drivers/standalone-ethernet-preview.md "$dest/LUNA.TXT"
for f in FRES.JLM I8255X.JLM ETHINIT.COM NTEST.COM FD01CHK.COM; do
    test -s "out/$f"
    cp "out/$f" "$dest/$f"
done
(cd "$dest"; sha256sum FRES.JLM I8255X.JLM ETHINIT.COM NTEST.COM FD01CHK.COM >SHA256.TXT; cat SHA256.TXT)
if [ "${1:-}" = --qemu ]; then
    mkdir -p "$dest/qemu"
    cp out/ethernet-qemu/*.log "$dest/qemu/"
fi
