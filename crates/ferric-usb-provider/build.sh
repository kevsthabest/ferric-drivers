#!/bin/sh
# Default inventory, plus an explicit no-activation prepare diagnostic.
set -eu
cd "$(dirname "$0")/../.."
mkdir -p out
case "${FERRIC_USB_PREP:-0}" in
    0) feature=; define=; additional=; keep= ;;
    1) feature=prepare-only; define=-DUSB_PREP=1
       additional="-u usbstand_prepare_once -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_prepare_once --keep-symbol=usbstand_can_unload"
       nasm -f bin -o out/USBPREP.COM crates/ferric-usb-provider/asm/usbprep.asm
       python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/usbprep.asm ;;
    *) echo "Invalid USB prepare build mode" >&2; exit 1 ;;
esac
cargo build --release -p ferric-usb-provider --target targets/i386-unknown-none.json ${feature:+--features "$feature"}
# additional and keep contain only fixed argument lists above.
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld -u usbstand_inventory $additional \
    target/i386-unknown-none/release/libferric_usb_provider.a -o out/usbhost_core.o
# Remove names referenced only by garbage-collected controller sections.
objcopy --strip-unneeded --keep-symbol=usbstand_inventory $keep out/usbhost_core.o
python3 scripts/check_386_purity.py --require-code out/usbhost_core.o
if [ "${FERRIC_USB_PREP:-0}" = 0 ]; then
    test "$(nm --undefined-only out/usbhost_core.o | awk '{print $2}')" = usbstand_pci_read
else
    for symbol in $(nm --undefined-only out/usbhost_core.o | awk '{print $2}'); do
        case "$symbol" in
            usbstand_pci_read|usbstand_fres_ready|usbstand_fres_register|usbstand_fres_unregister|usbstand_fres_claim|usbstand_fres_release) ;;
            *) echo "Unexpected prepare dependency: $symbol" >&2; exit 1 ;;
        esac
    done
fi
if nm --defined-only out/usbhost_core.o | grep -E 'gate1_usb_|gate1_ehci_'; then
    echo "Inventory module unexpectedly carries a controller/runtime entry" >&2
    exit 1
fi
python3 crates/gate1-svc/elf32_to_coff.py out/usbhost_core.o out/usbhost_core.obj
nasm $define -f win32 -o out/usbhost_stub.obj crates/ferric-usb-provider/asm/usbhost_jlm.asm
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
