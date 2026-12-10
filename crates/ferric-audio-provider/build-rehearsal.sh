#!/bin/sh
# Deliberately separate non-shipping DOS resource rehearsal.
set -eu
cd "$(dirname "$0")/../.."
src=crates/ferric-audio-provider
mkdir -p out
cargo build --locked --release -p ferric-audio-provider --features cold-rehearsal --target targets/i386-unknown-none.json
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld \
    -u aud_cold_rehearse target/i386-unknown-none/release/libferric_audio_provider.a -o out/alisim_core.o
objcopy --strip-unneeded --keep-symbol=aud_cold_rehearse out/alisim_core.o
test -z "$(nm --undefined-only out/alisim_core.o)"
python3 scripts/check_386_purity.py --require-code out/alisim_core.o
python3 scripts/check_asm_purity.py "$src/asm/alisim_jlm.asm" "$src/asm/alisimt.asm"
python3 crates/gate1-svc/elf32_to_coff.py out/alisim_core.o out/alisim_core.obj
nasm -f win32 -o out/alisim_stub.obj "$src/asm/alisim_jlm.asm"
wlink format windows nt dll runtime native file out/alisim_stub.obj,out/alisim_core.obj \
    name out/ALISIM.DLL option start=DllMain,quiet export _ddb.1
python3 - <<'PY'
from pathlib import Path
import os, struct
p = Path("out/ALISIM.DLL")
b = bytearray(p.read_bytes())
o = struct.unpack_from("<I", b, 60)[0]
assert b[o:o+4] == b"PE\x00\x00"
b[o:o+4] = b"PX\x00\x00"
struct.pack_into("<I", b, o + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
p.with_suffix(".JLM").write_bytes(b)
PY
sha256sum out/ALISIM.JLM
nasm -f bin -o out/ALISIMT.COM "$src/asm/alisimt.asm"
