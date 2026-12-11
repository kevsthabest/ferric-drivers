#!/bin/sh
# Deliberately separate non-shipping codec-only review artefacts.
set -eu
cd "$(dirname "$0")/../.."
src=crates/ferric-audio-provider
mkdir -p out
cargo build --locked --release -p ferric-audio-provider --features reviewed-setup --target targets/i386-unknown-none.json
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld \
    -u aud_preview_probe -u aud_setup_once -u aud_setup_grade -u aud_setup_can_unload -u aud_setup_route -u aud_setup_cold_check -u aud_setup_evidence -u aud_setup_preflight \
    target/i386-unknown-none/release/libferric_audio_provider.a -o out/aliaset_core.o
objcopy --strip-unneeded --keep-symbol=aud_preview_probe --keep-symbol=aud_setup_once \
    --keep-symbol=aud_setup_grade --keep-symbol=aud_setup_can_unload --keep-symbol=aud_setup_route --keep-symbol=aud_setup_cold_check \
    --keep-symbol=aud_setup_evidence --keep-symbol=aud_setup_preflight out/aliaset_core.o
for symbol in $(nm --undefined-only out/aliaset_core.o | awk '{print $2}'); do
    case "$symbol" in
        aud_preview_cfg_read|aud_setup_cfg_write|aud_setup_fres_ready|aud_setup_fres_register|aud_setup_fres_unregister|aud_setup_fres_claim|aud_setup_fres_release) ;;
        *) echo "Unexpected setup dependency: $symbol" >&2; exit 1;;
    esac
done
python3 scripts/check_386_purity.py --require-code out/aliaset_core.o
python3 scripts/check_asm_purity.py "$src/asm/aliaud_jlm.asm" "$src/asm/aliinfo.asm"
python3 crates/gate1-svc/elf32_to_coff.py out/aliaset_core.o out/aliaset_core.obj
nasm -DAUDIO_SETUP=1 -f win32 -o out/aliaset_stub.obj "$src/asm/aliaud_jlm.asm"
nasm -DAUDIO_SETUP=1 -f bin -o out/ALISCHK.COM "$src/asm/aliinfo.asm"
wlink format windows nt dll runtime native file out/aliaset_stub.obj,out/aliaset_core.obj \
    name out/ALIASET.DLL option start=DllMain,quiet export _ddb.1
python3 - <<'PY'
from pathlib import Path
import os, struct
p = Path("out/ALIASET.DLL")
b = bytearray(p.read_bytes())
o = struct.unpack_from("<I", b, 60)[0]
assert b[o:o+4] == b"PE\x00\x00"
b[o:o+4] = b"PX\x00\x00"
struct.pack_into("<I", b, o + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
p.with_suffix(".JLM").write_bytes(b)
PY
sha256sum out/ALIASET.JLM out/ALISCHK.COM
