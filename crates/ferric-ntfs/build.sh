#!/bin/sh
set -eu

# Build standalone Stage F NTFS JLM (out/NTFS.JLM, DDB 0xFD03) inside ferric-dos-build:gate1.
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
cd "${ROOT_DIR}"

OUT_DIR="${ROOT_DIR}/out"
mkdir -p "${OUT_DIR}"

PKG=ferric-ntfs
LIB_A="target/i386-unknown-none/release/libferric_ntfs.a"
BASE_KEEP='-u ntfs_jlm_init -u ntfs_jlm_dir -u ntfs_jlm_open -u ntfs_jlm_read_chunk'
JLM_RUST_OBJ="${OUT_DIR}/ferric_ntfs_jlm.o"
JLM_RUST_COFF="${OUT_DIR}/ferric_ntfs_jlm_coff.obj"
JLM_STUB_OBJ="${OUT_DIR}/ntfs_jlm_stub.obj"
MODULE=NTFS
NTFS_DEFINE=
NTFS_FEATURE=
NTFS_KEEP=
case "${FERRIC_NTFS_USB_RO:-0}" in
    0) ;;
    1) MODULE=NTFSUSB; NTFS_DEFINE=-DNTFS_USB_RO=1 ;;
    2|6) MODULE=NTFSRED; NTFS_DEFINE='-DNTFS_USB_RO=1 -DNTFS_REDIRECT=1'
       NTFS_FEATURE=dos-redirector
       NTFS_KEEP='-u ntfs_redir_call -u ntfs_redir_attach -u ntfs_redir_attached'
       if [ "$FERRIC_NTFS_USB_RO" = 6 ]; then
           MODULE=NTFSNX
           NTFS_DEFINE="$NTFS_DEFINE -DNATIVE_EXFAT_PROVIDER=1"
       fi ;;
    3|4|5) MODULE=EXFATRO; NTFS_DEFINE='-DNTFS_USB_RO=1 -DNTFS_REDIRECT=1 -DEXFAT_USB_ONLY=1'
       PKG=ferric-exfat-usb
       LIB_A="target/i386-unknown-none/release/libferric_exfat_usb.a"
       BASE_KEEP='-u ntfs_jlm_init'
       NTFS_KEEP='-u ntfs_redir_call -u ntfs_redir_attach -u ntfs_redir_attached'
       if [ "$FERRIC_NTFS_USB_RO" != 3 ]; then
           MODULE=EXFATWR
           NTFS_FEATURE=qemu-create-fixture
           NTFS_DEFINE="$NTFS_DEFINE -DEXFAT_USB_FIXTURE=1"
           if [ "$FERRIC_NTFS_USB_RO" = 5 ]; then
               MODULE=EXFATNX
               NTFS_FEATURE="$NTFS_FEATURE,native-exfat-candidate"
               NTFS_DEFINE="$NTFS_DEFINE -DNATIVE_EXFAT_PROVIDER=1"
           fi
       fi ;;
    *) echo 'Invalid NTFS build mode'  >&2; exit 1 ;;
esac
echo "[ferric-ntfs] 1/5 Building freestanding 32-bit Rust NTFS module (i386-unknown-none)..."
cargo build --release -p "$PKG" --target targets/i386-unknown-none.json ${NTFS_FEATURE:+--features "$NTFS_FEATURE"}
JLM_DLL="${OUT_DIR}/${MODULE}.DLL"
JLM_PX="${OUT_DIR}/${MODULE}.JLM"

echo "[ferric-ntfs] 2/5 Partial-linking Rust object and verifying 386 purity..."
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld \
     $BASE_KEEP $NTFS_KEEP \
    "${LIB_A}" -o "${JLM_RUST_OBJ}"
python3 scripts/check_386_purity.py --require-code "${JLM_RUST_OBJ}"

echo "[ferric-ntfs] 3/5 Converting ELF32->COFF and assembling ntfs_jlm.asm..."
python3 crates/gate1-svc/elf32_to_coff.py "${JLM_RUST_OBJ}" "${JLM_RUST_COFF}"
nasm $NTFS_DEFINE -f win32 -o "${JLM_STUB_OBJ}" crates/ferric-ntfs/asm/ntfs_jlm.asm
python3 scripts/check_asm_purity.py crates/ferric-ntfs/asm/ntfs_jlm.asm

echo "[ferric-ntfs] 4/5 Linking relocatable PE32 JLM out/NTFS.DLL and PX-patching..."
wlink format windows nt dll runtime native \
    file "${JLM_STUB_OBJ},${JLM_RUST_COFF}" \
    name "${JLM_DLL}" \
    option start=DllMain,quiet \
    export _ddb.1
python3 - "${JLM_DLL}" "${JLM_PX}" <<'PY'
import os, struct, sys
from pathlib import Path
data = bytearray(open(sys.argv[1], "rb").read())
pe_off = struct.unpack_from("<I", data, 0x3C)[0]
assert data[pe_off : pe_off + 4] == b"PE\x00\x00", f"unexpected PE sig at {pe_off:#x}"
data[pe_off : pe_off + 4] = b"PX\x00\x00"
if Path(sys.argv[2]).stem in {"NTFSUSB", "NTFSRED", "EXFATRO", "EXFATWR", "EXFATNX", "NTFSNX"}:
    struct.pack_into("<I", data, pe_off + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
open(sys.argv[2], "wb").write(data)
PY

echo "[ferric-ntfs] 5/5 Verifying read-only guardrail..."
python3 scripts/check_readonly.py "crates/$PKG"
python3 scripts/check_readonly.py --disasm "${JLM_DLL}"

JLM_SIZE="$(wc -c < "${JLM_PX}")"
echo "[ferric-ntfs] Built ${JLM_PX} (${JLM_SIZE} B, PX-patched)"
sha256sum "${JLM_DLL}" "${JLM_PX}"

if [ "$MODULE" = NTFSUSB ]; then
    nasm -f bin -o "${OUT_DIR}/NTFSCHK.COM" crates/ferric-ntfs/asm/ntfs_check.asm
    python3 scripts/check_asm_purity.py crates/ferric-ntfs/asm/ntfs_check.asm
fi

if [ "$MODULE" = NTFSRED ]; then
    nasm -DNTFS_REDIRECT=1 -f bin -o "${OUT_DIR}/NREDIR.COM" crates/cbprobe/asm/xredir.asm
    python3 scripts/check_asm_purity.py crates/cbprobe/asm/xredir.asm
fi

if [ "$MODULE" = EXFATRO ]; then
    python3 scripts/check_readonly.py crates/ferric-ntfs/src/redir.rs crates/ferric-exfat/src/exfat_ro.rs
    nasm -DNTFS_REDIRECT=1 -DEXFAT_REDIRECT=1 -f bin -o "${OUT_DIR}/EREDIR.COM" crates/cbprobe/asm/xredir.asm
    python3 scripts/check_asm_purity.py crates/cbprobe/asm/xredir.asm
fi

if [ "$MODULE" = EXFATWR ]; then
    nasm -DNTFS_REDIRECT=1 -DEXFAT_REDIRECT=1 -DEXFAT_WRITE_FIXTURE=1 -f bin -o "${OUT_DIR}/EXWRDIR.COM" crates/cbprobe/asm/xredir.asm
fi

if [ "$MODULE" = EXFATNX ]; then
    nasm -DNTFS_REDIRECT=1 -DEXFAT_REDIRECT=1 -DEXFAT_WRITE_FIXTURE=1 -f bin -o "${OUT_DIR}/EXNWRDIR.COM" crates/cbprobe/asm/xredir.asm
fi
if [ "$MODULE" = NTFSNX ]; then
    nasm -DNTFS_REDIRECT=1 -f bin -o "${OUT_DIR}/NXREDIR.COM" crates/cbprobe/asm/xredir.asm
fi
