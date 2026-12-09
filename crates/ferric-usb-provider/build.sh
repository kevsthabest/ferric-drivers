#!/bin/sh
# Inventory-only USBHOST.JLM. Only usbstand_inventory is linked from Rust.
set -eu
cd "$(dirname "$0")/../.."
mkdir -p out
cargo build --release -p ferric-usb-provider --target targets/i386-unknown-none.json
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld -u usbstand_inventory \
    target/i386-unknown-none/release/libferric_usb_provider.a -o out/usbhost_core.o
# The partial link leaves undefined names from discarded Rust sections.
# Strip them, then require the sole live external reference to be PCI read.
objcopy --strip-unneeded --keep-symbol=usbstand_inventory out/usbhost_core.o
python3 scripts/check_386_purity.py --require-code out/usbhost_core.o
test "$(nm --undefined-only out/usbhost_core.o | awk '{print $2}')" = usbstand_pci_read
if nm --defined-only out/usbhost_core.o | grep -E 'gate1_usb_|gate1_ehci_'; then
    echo "Inventory module unexpectedly carries a controller/runtime entry" >&2
    exit 1
fi
python3 crates/gate1-svc/elf32_to_coff.py out/usbhost_core.o out/usbhost_core.obj
nasm -f win32 -o out/usbhost_stub.obj crates/ferric-usb-provider/asm/usbhost_jlm.asm
nasm -f bin -o out/USBINFO.COM crates/ferric-usb-provider/asm/usbinfo.asm
python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/usbhost_jlm.asm crates/ferric-usb-provider/asm/usbinfo.asm
wlink format windows nt dll runtime native file out/usbhost_stub.obj,out/usbhost_core.obj \
    name out/USBHOST.DLL option start=DllMain,quiet export _ddb.1
python3 - <<'PY'
from pathlib import Path
import struct
b = bytearray(Path("out/USBHOST.DLL").read_bytes())
o = struct.unpack_from("<I", b, 60)[0]
assert b[o:o+4] == b"PE\x00\x00"
b[o:o+4] = b"PX\x00\x00"
# Fixed PE timestamp from the pinned build environment, zero outside it.
import os
struct.pack_into("<I", b, o + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
Path("out/USBHOST.JLM").write_bytes(b)
PY
python3 scripts/check_readonly.py crates/ferric-usb-provider
python3 scripts/check_readonly.py --disasm out/USBHOST.DLL
sha256sum out/USBHOST.JLM out/USBINFO.COM
