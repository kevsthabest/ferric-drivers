#!/bin/sh
set -eu

# Build standalone CardBus discovery JLM (out/CARDBUS.JLM, DDB 0xFD09).
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
cd "${ROOT_DIR}"

OUT_DIR="${ROOT_DIR}/out"
mkdir -p "${OUT_DIR}"
nasm -f bin -o out/CBSTART.COM crates/ferric-cb-provider/asm/cbstart.asm
nasm -f bin -o out/CBSTOP.COM crates/ferric-cb-provider/asm/cbstop.asm



echo "[ferric-cb-provider] 1/5 Building freestanding 32-bit Rust CardBus module (i386-unknown-none)..."
case "${FERRIC_RETAINED_BENCH:-0}" in
    0) set -- ;;
    1) set -- --features retained-bench ;;
    *) echo "Invalid retained bench build mode" >&2; exit 2 ;;
esac
cargo build --release -p ferric-cb-provider --target targets/i386-unknown-none.json "$@"

LIB_A="target/i386-unknown-none/release/libferric_cb_provider.a"
JLM_RUST_OBJ="${OUT_DIR}/ferric_cb_provider_jlm.o"
JLM_RUST_COFF="${OUT_DIR}/ferric_cb_provider_jlm_coff.obj"
JLM_STUB_OBJ="${OUT_DIR}/cb_jlm_stub.obj"
JLM_DLL="${OUT_DIR}/CARDBUS.DLL"
JLM_PX="${OUT_DIR}/CARDBUS.JLM"

echo "[ferric-cb-provider] 2/5 Partial-linking Rust object and verifying 386 purity..."
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld     -u cb_version -u cb_probe_count -u cb_query -u cb_acquire -u cb_release -u cb_start_audited -u cb_shutdown -u cb_audit -u cb_dma_master -u cb_start_trace -u cb_reassert_stage5 "${LIB_A}" -o "${JLM_RUST_OBJ}"
python3 scripts/check_386_purity.py --require-code "${JLM_RUST_OBJ}"

echo "[ferric-cb-provider] 3/5 Converting ELF32->COFF and assembling cb_jlm.asm..."
python3 crates/gate1-svc/elf32_to_coff.py "${JLM_RUST_OBJ}" "${JLM_RUST_COFF}"
nasm -f win32 -o "${JLM_STUB_OBJ}" crates/ferric-cb-provider/asm/cb_jlm.asm
python3 scripts/check_asm_purity.py crates/ferric-cb-provider/asm/cb_jlm.asm crates/ferric-cb-provider/asm/cbstart.asm crates/ferric-cb-provider/asm/cbstop.asm

echo "[ferric-cb-provider] 4/5 Linking relocatable PE32 JLM out/CARDBUS.DLL and PX-patching..."
wlink format windows nt dll runtime native     file "${JLM_STUB_OBJ},${JLM_RUST_COFF}"     name "${JLM_DLL}"     option start=DllMain,quiet     export _ddb.1
python3 - "${JLM_DLL}" "${JLM_PX}" <<'PY'
import struct, sys
data = bytearray(open(sys.argv[1], "rb").read())
pe_off = struct.unpack_from("<I", data, 0x3C)[0]
assert data[pe_off : pe_off + 4] == b"PE\x00\x00", f"unexpected PE sig at {pe_off:#x}"
data[pe_off : pe_off + 4] = b"PX\x00\x00"
open(sys.argv[2], "wb").write(data)
PY

echo "[ferric-cb-provider] 5/5 Verifying read-only guardrail..."
python3 scripts/check_readonly.py crates/ferric-cb-provider
python3 scripts/check_readonly.py --disasm "${JLM_DLL}"

JLM_SIZE="$(wc -c < "${JLM_PX}")"
echo "[ferric-cb-provider] Built ${JLM_PX} (${JLM_SIZE} B, PX-patched)"
sha256sum "${JLM_DLL}" "${JLM_PX}"
