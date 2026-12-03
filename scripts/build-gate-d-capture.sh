#!/bin/sh
# Diagnostic candidate only. Run after build-drivers.sh in the pinned container.
set -eu
cd "$(dirname "$0")/.."
dst=out/gate-d
mkdir -p "$dst"
# Pin normal .text/.data to reviewed pre-collector head 69e7777.
# Use the actual default stub object; COFF headers carry time/file metadata.
objcopy --dump-section .text="$dst/baseline.text" \
    --dump-section .data="$dst/baseline.data" out/ath_jlm_stub.obj "$dst/baseline-copy.obj"
(
    cd "$dst"
    sha256sum -c <<'PINS'
0760d79f286b1ee35e5bfaa8230708182985461134eff6d7fccc693737fd3ea0  baseline.text
a5a4548ec9e96221ff0f0ca14abc78deb285933a2d029ac37c493f8aa8d3a1f2  baseline.data
PINS
)
nasm -DGATE_D_CAPTURE=1 -f win32 -o "$dst/stub.obj" crates/ferric-ath-provider/asm/ath_jlm.asm
nasm -f bin -o "$dst/GATEDMM.COM" crates/ferric-ath-provider/asm/gatedmm.asm
python3 scripts/check_asm_purity.py crates/ferric-ath-provider/asm/gatedmm.asm
wlink format windows nt dll runtime native \
    file "$dst/stub.obj,out/ferric_ath_provider_jlm_coff.obj" \
    name "$dst/ATH5K.DLL" option start=DllMain,quiet export _ddb.1
python3 - "$dst" <<'PY'
import struct
import sys
from pathlib import Path

root = Path(sys.argv[1])
data = bytearray((root / "ATH5K.DLL").read_bytes())
offset, = struct.unpack_from("<I", data, 0x3C)
if data[offset:offset+4] != b"PE\0\0":
    raise SystemExit("Diagnostic JLM does not have a PE signature")
data[offset:offset+4] = b"PX\0\0"
(root / "ATH5K.JLM").write_bytes(data)
PY
python3 scripts/normalize_pe_timestamp.py "$dst/ATH5K.JLM"
python3 scripts/check_readonly.py --disasm "$dst/ATH5K.DLL"
sha256sum "$dst/ATH5K.JLM" "$dst/GATEDMM.COM"
