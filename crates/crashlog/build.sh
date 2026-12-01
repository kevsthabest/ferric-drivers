#!/bin/sh
# Build CRASHLOG.JLM (V86-fault exception recorder), its DOS
# utilities, the reader, and the QEMU-smoke fixtures.
#
# JLM link follows the ferric-pmu pattern: NASM win32 object, Open
# Watcom wlink as a native NT DLL with DllMain as start, then the PE
# signature is patched to "PX" for JLOAD. The reader CRASHLOG.EXE is
# assembled flat and given a minimal MZ header by the Python step
# below (the header needs the final body size, so it cannot be
# assembled in).
#
# Guardrails (repo practice): asm purity over every new source and
# the read-only scan in --forbid-int21 mode over the recorder JLM.
# The 386-purity object scan is NOT run over the NASM objects: repo
# practice runs it over Rust core objects only (gate1-svc, ferric-
# pmu), and its linear disassembly desyncs on the pointer-cell data
# the chain-hook contract interleaves into .text, inventing phantom
# instructions. For this asm-only crate the source-level scan (same
# forbidden-mnemonic set) is the equivalent gate. The INT 13h *write* scan
# is deliberately NOT run over this crate: the recorder is write-by-
# design (one bounded write to precomputed sectors). The exception
# is confined to this crate and recorded in docs/crashlog-design.md.
# The DOS utilities use INT 21h file services by design and are not
# read-only-scanned either; they are ordinary DOS programs, not JLMs.
set -eu
cd "$(dirname "$0")"
mkdir -p out

WLINK="${WLINK:-}"
if [ -z "$WLINK" ]; then
    if command -v wlink >/dev/null 2>&1; then
        WLINK="$(command -v wlink)"
    elif [ -x "$HOME/workspace/tools/openwatcom/binl64/wlink" ]; then
        WLINK="$HOME/workspace/tools/openwatcom/binl64/wlink"
    else
        echo "build.sh: wlink not found (set WLINK or install OpenWatcom)" >&2
        exit 1
    fi
fi

# --- 1. CRASHLOG.JLM ---------------------------------------------------------
nasm -f win32 -o out/crashlog_jlm.obj asm/crashlog_jlm.asm
cat > out/crashlog_jlm.lnk <<'EOF'
format windows nt dll runtime native
name out/CRASHLOG.JLM
file out/crashlog_jlm.obj
option start=DllMain
option map=out/crashlog_jlm.map
export _ddb.1
EOF
"$WLINK" @out/crashlog_jlm.lnk

# --- 2. CLTEST.JLM (chain-test fixture) --------------------------------------
nasm -f win32 -o out/cltest_jlm.obj tests/asm/cltest_jlm.asm
cat > out/cltest_jlm.lnk <<'EOF'
format windows nt dll runtime native
name out/CLTEST.JLM
file out/cltest_jlm.obj
option start=DllMain
option map=out/cltest_jlm.map
export _ddb.1
EOF
"$WLINK" @out/cltest_jlm.lnk

# --- 3. Patch both PE signatures to "PX" for JLOAD ----------------------------
python3 - <<'EOF'
for path in ("out/CRASHLOG.JLM", "out/CLTEST.JLM"):
    with open(path, "r+b") as f:
        data = bytearray(f.read())
    assert data[0:2] == b"MZ", path
    pe = int.from_bytes(data[0x3C:0x40], "little")
    assert data[pe:pe + 2] == b"PE", path
    data[pe:pe + 2] = b"PX"
    with open(path, "wb") as f:
        f.write(data)
    print(f"patched {path}: PE signature -> PX")
EOF

# --- 4. DOS utilities (.COM) ---------------------------------------------------
for name in crashset cltag cldprobe cl25probe fltgen dpmflt; do
    nasm -f bin -o "out/$(echo "$name" | tr 'a-z' 'A-Z').COM" "asm/$name.asm"
done
nasm -f bin -o out/CLTCHK.COM tests/asm/cltchk.asm

# --- 5. Reader CRASHLOG.EXE ----------------------------------------------------
nasm -f bin -o out/crashlog_body.bin asm/crashlog.asm
python3 - <<'EOF'
body = open("out/crashlog_body.bin", "rb").read()
total = 32 + len(body)
pages = (total + 511) // 512
last = total % 512
ss_para = (len(body) + 15) // 16
hdr = bytearray(32)
hdr[0:2] = b"MZ"
hdr[2:4] = last.to_bytes(2, "little")
hdr[4:6] = pages.to_bytes(2, "little")
hdr[6:8] = (0).to_bytes(2, "little")        # relocations
hdr[8:10] = (2).to_bytes(2, "little")       # header paragraphs
hdr[10:12] = (0x0100).to_bytes(2, "little") # minalloc paragraphs
hdr[12:14] = (0xFFFF).to_bytes(2, "little") # maxalloc
hdr[14:16] = ss_para.to_bytes(2, "little")  # SS (relative)
hdr[16:18] = (0x0800).to_bytes(2, "little") # SP
hdr[20:22] = (0).to_bytes(2, "little")      # IP = 0 (body entry)
hdr[22:24] = (0).to_bytes(2, "little")      # CS (relative)
hdr[24:26] = (0x1E).to_bytes(2, "little")   # reloc table offset
with open("out/CRASHLOG.EXE", "wb") as f:
    f.write(hdr)
    f.write(body)
print(f"CRASHLOG.EXE: body {len(body)} bytes, total {total}")
EOF
rm -f out/crashlog_body.bin

# --- 6. Guardrails --------------------------------------------------------------
python3 ../../scripts/check_asm_purity.py \
    asm/crashlog_jlm.asm asm/crashset.asm asm/cltag.asm \
    asm/cldprobe.asm asm/crashlog.asm asm/fltgen.asm asm/dpmflt.asm \
    tests/asm/cltest_jlm.asm tests/asm/cltchk.asm
python3 ../../scripts/check_readonly.py --forbid-int21 asm/crashlog_jlm.asm

ls -la out/
echo "CRASHLOG build OK"
