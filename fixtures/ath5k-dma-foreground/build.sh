#!/bin/sh
# Opt-in isolated module, deliberately not packaged by shipping builds.
set -eu
cd "$(dirname "$0")/../.."
src=fixtures/ath5k-dma-foreground
out="${1:-out/dma-foreground-qemu}"
mkdir -p "$out"
nasm -f bin "$src/dos-client.asm" -o "$out/FGRUN.COM"
nasm -f bin -DWRONG_ECHO=1 "$src/dos-client.asm" -o "$out/FGBAD.COM"
nasm -f bin -DSKIP_ECHO "$src/dos-client.asm" -o "$out/FGSKIP.COM"
nasm -f bin -DWRAP_BUFFER -DREFUSED_OPS=0 "$src/dos-client.asm" -o "$out/FGWRAP.COM"
nasm -f bin -DWRONG_ECHO=10 -DREFUSED_OPS=9 "$src/dos-client.asm" -o "$out/FGLATE.COM"
nasm -f bin -DWRONG_BINDING=12 "$src/dos-client.asm" -o "$out/FGBOOT.COM"
nasm -f bin -DWRONG_BINDING=28 "$src/dos-client.asm" -o "$out/FGID.COM"
nasm -f bin -DWRONG_BINDING=44 "$src/dos-client.asm" -o "$out/FGMAP.COM"
cargo build --locked --release --manifest-path "$src/Cargo.toml" \
    --target "$PWD/targets/i386-unknown-none.json" --target-dir "$out/target" \
    -Z build-std=core -Z json-target-spec
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld \
    -u qfg_dispatch "$out/target/i386-unknown-none/release/libath5k_dma_foreground.a" -o "$out/rust.o"
python3 scripts/check_386_purity.py --require-code "$out/rust.o"
python3 crates/gate1-svc/elf32_to_coff.py "$out/rust.o" "$out/rust.obj"
nasm -f win32 "$src/stub.asm" -o "$out/stub.obj"
printf 'EXPORTS\nddb @1\n' > "$out/fgreh.def"
ld -m i386pe --dll --subsystem native --enable-reloc-section --entry DllMain \
    -o "$out/FGREH.DLL" "$out/stub.obj" "$out/rust.obj" "$out/fgreh.def"
python3 - "$out" <<'PY'
from pathlib import Path
import struct, sys
p = Path(sys.argv[1])
data = bytearray((p / "FGREH.DLL").read_bytes())
pe, = struct.unpack_from("<I", data, 0x3c)
assert data[pe:pe+4] == b"PE\0\0"
# GNU PE ld emits a single empty import terminator. JLOAD rejects any
# nonzero import directory RVA, so remove it only when demonstrably empty.
sections, = struct.unpack_from("<H", data, pe+6)
opt_size, = struct.unpack_from("<H", data, pe+20)
opt = pe + 24
assert struct.unpack_from("<H", data, opt)[0] == 0x10b
imp_entry = opt + 96 + 8
imp_rva, imp_size = struct.unpack_from("<II", data, imp_entry)
if imp_rva:
    for i in range(sections):
        section = opt + opt_size + i * 40
        vsize, rva, size, start = struct.unpack_from("<IIII", data, section + 8)
        if rva == imp_rva:
            assert imp_size == vsize == 20 and size >= 20
            assert data[start:start+20] == bytes(20)
            struct.pack_into("<II", data, imp_entry, 0, 0)
            break
    else:
        raise ValueError("import directory is not an empty linker terminator")
data[pe:pe+4] = b"PX\0\0"
(p / "FGREH.JLM").write_bytes(data)
PY
python3 scripts/normalize_pe_timestamp.py "$out/FGREH.JLM"

(cd "$out" && sha256sum FGREH.JLM FGRUN.COM FGBAD.COM FGSKIP.COM FGWRAP.COM FGLATE.COM FGBOOT.COM FGID.COM FGMAP.COM > SHA256SUMS)
