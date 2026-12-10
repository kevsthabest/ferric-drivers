#!/bin/sh
# This target builds only a read-only preflight; no activation variant.
set -eu
cd "$(dirname "$0")/../.."
src=crates/ferric-audio-provider
mkdir -p out
cargo build --release -p ferric-audio-provider --target targets/i386-unknown-none.json
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld -u aud_preview_probe \
    target/i386-unknown-none/release/libferric_audio_provider.a -o out/aliaud_core.o
objcopy --strip-unneeded --keep-symbol=aud_preview_probe out/aliaud_core.o
test "$(nm --undefined-only out/aliaud_core.o | awk '{print $2}')" = aud_preview_cfg_read
python3 scripts/check_386_purity.py --require-code out/aliaud_core.o
python3 scripts/check_asm_purity.py "$src/asm/aliaud_jlm.asm" "$src/asm/aliinfo.asm"
python3 crates/gate1-svc/elf32_to_coff.py out/aliaud_core.o out/aliaud_core.obj
nasm -f win32 -o out/aliaud_stub.obj "$src/asm/aliaud_jlm.asm"
nasm -f bin -o out/ALIINFO.COM "$src/asm/aliinfo.asm"
wlink format windows nt dll runtime native file out/aliaud_stub.obj,out/aliaud_core.obj \
    name out/ALIAUD.DLL option start=DllMain,quiet export _ddb.1
python3 - <<'PY'
from pathlib import Path
import os, struct
p = Path("out/ALIAUD.DLL")
b = bytearray(p.read_bytes())
o = struct.unpack_from("<I", b, 60)[0]
assert b[o:o+4] == b"PE\x00\x00"
b[o:o+4] = b"PX\x00\x00"
struct.pack_into("<I", b, o + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
p.with_suffix(".JLM").write_bytes(b)
PY
python3 scripts/check_readonly.py "$src"
python3 scripts/check_readonly.py --disasm out/ALIAUD.DLL
sha256sum out/ALIAUD.JLM out/ALIINFO.COM
