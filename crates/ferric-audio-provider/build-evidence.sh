#!/bin/sh
# Standalone observation build; never link the ALIASET mutation transport.
set -eu
cd "$(dirname "$0")/../.."
src=crates/ferric-audio-provider
drop=out/ali-evidence
mkdir -p "$drop"
cargo build --locked --release -p ferric-audio-provider --features reviewed-setup --target targets/i386-unknown-none.json
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld \
    -u aud_preview_probe -u aud_setup_evidence \
    target/i386-unknown-none/release/libferric_audio_provider.a -o "$drop/core.o"
defined=$(nm --defined-only "$drop/core.o" | awk '{print $3}')
if printf '%s\n' "$defined" | grep -Eq '^aud_setup_(cfg_write|fres_.*|once|route|cold_check|grade|can_unload)$'; then
    echo "Unexpected mutable or non-observation entry point" >&2
    exit 1
fi
if objdump -d "$drop/core.o" | grep -Eq '[[:space:]]out(b|w|l)?[[:space:]]'; then
    echo "Unexpected output instruction in Rust observation core" >&2
    exit 1
fi
objcopy --strip-unneeded --keep-symbol=aud_preview_probe --keep-symbol=aud_setup_evidence "$drop/core.o"
undefined=$(nm --undefined-only "$drop/core.o" | awk '{print $2}')
printf 'Evidence link undefined symbols after stripping:\n%s\n' "$undefined"
if [ "$undefined" != aud_preview_cfg_read ]; then
    echo "Unexpected ALIEVID dependency" >&2
    exit 1
fi
python3 scripts/check_386_purity.py --require-code "$drop/core.o"
python3 scripts/check_asm_purity.py "$src/asm/aliaud_jlm.asm" "$src/asm/aliinfo.asm" "$src/asm/alievid_refuse.asm"
python3 crates/gate1-svc/elf32_to_coff.py "$drop/core.o" "$drop/core.obj"
nasm -DAUDIO_EVIDENCE=1 -f win32 -o "$drop/stub.obj" "$src/asm/aliaud_jlm.asm"
nasm -DAUDIO_EVIDENCE=1 -f bin -o "$drop/ALISCHK.COM" "$src/asm/aliinfo.asm"
nasm -f bin -o "$drop/ALIEVTST.COM" "$src/asm/alievid_refuse.asm"
wlink format windows nt dll runtime native file "$drop/stub.obj","$drop/core.obj" \
    name "$drop/ALIEVID.DLL" option start=DllMain,quiet export _ddb.1
python3 - <<'PY'
from pathlib import Path
import os, struct
source = Path("out/ali-evidence/ALIEVID.DLL")
image = bytearray(source.read_bytes())
pe, = struct.unpack_from("<I", image, 60)
assert image[pe:pe+4] == b"PE\x00\x00"
image[pe:pe+4] = b"PX\x00\x00"
struct.pack_into("<I", image, pe + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
source.with_suffix(".JLM").write_bytes(image)
PY
sha256sum "$drop/ALIEVID.JLM" "$drop/ALISCHK.COM"
