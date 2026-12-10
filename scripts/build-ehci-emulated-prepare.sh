#!/bin/sh
# Build an alternative FD0C prepare-only fixture, not a physical USB driver.
set -eu
cd "$(dirname "$0")/.."
mkdir -p out
crate=crates/ferric-usb-provider
cargo build --release -p ferric-usb-provider --target targets/i386-unknown-none.json     --features emulated-ehci-prepare
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld -u usbstand_inventory     -u usbstand_ehci_prepare_once -u usbstand_can_unload     target/i386-unknown-none/release/libferric_usb_provider.a -o out/ehcprep_core.o
objcopy --strip-unneeded --keep-symbol=usbstand_inventory --keep-symbol=usbstand_ehci_prepare_once     --keep-symbol=usbstand_can_unload out/ehcprep_core.o
python3 scripts/check_386_purity.py --require-code out/ehcprep_core.o
for symbol in $(nm --undefined-only out/ehcprep_core.o | awk '{print $2}'); do
    case "$symbol" in
        usbstand_pci_read|usbstand_fres_ready|usbstand_fres_register|usbstand_fres_unregister|usbstand_fres_claim|usbstand_fres_release|usbstand_fw_cfg|usbstand_ehci_reserve|usbstand_ehci_commit|usbstand_ehci_unmap) ;;
        *) echo "Unexpected EHCI prepare dependency: $symbol" >&2; exit 1 ;;
    esac
done
if nm --defined-only out/ehcprep_core.o | grep -E 'gate1_(ehci|usb)_|usbstand_emulated_'; then
    echo 'EHCI prepare unexpectedly carries a controller runtime entry' >&2
    exit 1
fi
python3 crates/gate1-svc/elf32_to_coff.py out/ehcprep_core.o out/ehcprep_core.obj
nasm -DUSB_EHCI=1 -f bin -o out/EHCPREP.COM "$crate/asm/usbprep.asm"
python3 scripts/check_asm_purity.py "$crate/asm/usbhost_jlm.asm" "$crate/asm/usbprep.asm"
build_fixture() {
    image="$1"
    shift
    nasm -DUSB_PREP=1 -DUSB_EHCI=1 "$@" -f win32 -o out/ehcprep_stub.obj "$crate/asm/usbhost_jlm.asm"
    wlink format windows nt dll runtime native file out/ehcprep_stub.obj,out/ehcprep_core.obj \
        name "out/$image.DLL" option start=DllMain,quiet export _ddb.1
    python3 - "$image" <<'PYFIX'
from pathlib import Path
import os
import struct
import sys

image = Path("out") / sys.argv[1]
b = bytearray(image.with_suffix(".DLL").read_bytes())
offset = struct.unpack_from("<I", b, 60)[0]
assert b[offset:offset+4] == b"PE\x00\x00"
b[offset:offset+4] = b"PX\x00\x00"
struct.pack_into("<I", b, offset + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
image.with_suffix(".JLM").write_bytes(b)
PYFIX
    python3 scripts/check_readonly.py --disasm "out/$image.DLL"
    sha256sum "out/$image.JLM"
}
build_fixture EHCPREP
case "${FERRIC_EHCI_TEST_RETENTION:-0}" in
    0) ;;
    1) build_fixture EHCHOLD -DUSB_EHCI_TEST_RETAIN=1 ;;
    *) echo 'invalid EHCI retention build option' >&2; exit 1 ;;
esac
python3 scripts/check_readonly.py "$crate"
sha256sum out/EHCPREP.COM
