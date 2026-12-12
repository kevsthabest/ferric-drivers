#!/bin/sh
# Default to the QEMU fixture. Native NEC admission is separately selected.
set -eu
cd "$(dirname "$0")/.."
mkdir -p out
crate=crates/ferric-usb-provider
mode=${FERRIC_EHCI_EMULATOR_READ:-0}
variant=${FERRIC_NEC_EHCI:-off}
stub=-DUSB_EHCI=1
case "$variant:$mode:${FERRIC_EHCI_TEST_RETENTION:-0}" in
    off:*) ;;
    native:0:0|fixture:0:0|cold:0:0) stub=-DUSB_EHCI_NEC=1 ;;
    *) echo 'conflicting NEC build options' >&2; exit 1 ;;
esac
case "$mode" in
    0) feature=emulated-ehci-prepare; symbol=usbstand_ehci_prepare_once; image=EHCPREP ;;
    1) feature=emulated-ehci-run; symbol=usbstand_ehci_run_once; image=EHCSECT
       test "${FERRIC_EHCI_TEST_RETENTION:-0}" = 0 ;;
    2) feature=emulated-ehci-fat; symbol=usbstand_ehci_mount_once; image=EHCFAT
       test "${FERRIC_EHCI_TEST_RETENTION:-0}" = 0 ;;
    3) feature=emulated-ehci-coexist; symbol=usbstand_ehci_mount_once; image=MIXFAT
       test "${FERRIC_EHCI_TEST_RETENTION:-0}" = 0 ;;
    4) feature=emulated-ehci-shared; symbol=usbstand_ehci_mount_once; image=SHRFAT
       test "${FERRIC_EHCI_TEST_RETENTION:-0}" = 0 ;;
    *) echo 'invalid EHCI emulator mode'  >&2; exit 1 ;;
esac
case "$variant" in
    cold) feature=nec-cold; symbol=usbstand_nec_ehci_once; image=NECCOLD ;;
    native) feature=ss2000m-ehci; symbol=usbstand_nec_ehci_once; image=NECEHCI ;;
    fixture) feature=nec-ehci-fixture; symbol=usbstand_nec_ehci_once; image=NECETST ;;
esac
block_symbols=''
if [ "$mode" -ge 2 ]; then block_symbols=usbstand_ehci_block; fi
cargo build --release -p ferric-usb-provider --target targets/i386-unknown-none.json     --features "$feature"
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld -u usbstand_inventory     -u "$symbol" ${block_symbols:+-u "$block_symbols"} -u usbstand_can_unload     target/i386-unknown-none/release/libferric_usb_provider.a -o out/ehcprep_core.o
objcopy --strip-unneeded --keep-symbol=usbstand_inventory --keep-symbol="$symbol" ${block_symbols:+--keep-symbol="$block_symbols"}     --keep-symbol=usbstand_can_unload out/ehcprep_core.o
python3 scripts/check_386_purity.py --require-code out/ehcprep_core.o
for symbol in $(nm --undefined-only out/ehcprep_core.o | awk '{print $2}'); do
    case "$symbol" in
        usbstand_pci_read|usbstand_fres_ready|usbstand_fres_register|usbstand_fres_unregister|usbstand_fres_claim|usbstand_fres_release|usbstand_ehci_reserve|usbstand_ehci_commit|usbstand_ehci_unmap) ;;
        usbstand_fw_cfg) test "$variant" != native && test "$variant" != cold ;;
        nec_pci16|nec_pci_bar) test "$variant" = cold ;;
        usbstand_set_command|usb_host_port_read8|usb_host_port_write8|usb_host_delay_ms) test "$mode" != 0 || test "$variant" = cold ;;
        *) echo "Unexpected EHCI prepare dependency: $symbol" >&2; exit 1 ;;
    esac
done
for entry in $(nm --defined-only out/ehcprep_core.o | awk '{print $3}' | grep -E '^(gate1_(ehci|usb)_|usbstand_emulated_)'); do
    case "$mode:$entry" in
        [234]:gate1_usb_msc_bpb|[234]:gate1_usb_msc_read_sec|[234]:gate1_usb_msc_media_check|4:gate1_usb_poll) ;;
        *) echo "Unexpected EHCI fixture runtime entry: $entry" >&2; exit 1 ;;
    esac
done
python3 crates/gate1-svc/elf32_to_coff.py out/ehcprep_core.o out/ehcprep_core.obj
python3 scripts/check_asm_purity.py "$crate/asm/usbhost_jlm.asm" "$crate/asm/usbprep.asm"
build_fixture() {
    fixture="$1"
    shift
    nasm -DUSB_PREP=1 "$stub" "$@" -f win32 -o out/ehcprep_stub.obj "$crate/asm/usbhost_jlm.asm"
    wlink format windows nt dll runtime native file out/ehcprep_stub.obj,out/ehcprep_core.obj \
        name "out/$fixture.DLL" option start=DllMain,quiet export _ddb.1
    python3 - "$fixture" <<'PYFIX'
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
    python3 scripts/check_readonly.py --disasm "out/$fixture.DLL"
    sha256sum "out/$fixture.JLM"
}
if [ "$variant" = cold ]; then
    nasm "$stub" -DUSB_NEC_COLD=1 -f bin -o out/NECCOLD.COM "$crate/asm/usbprep.asm"
    build_fixture NECCOLD -DUSB_NEC_COLD=1
elif [ "$variant" = native ]; then
    nasm "$stub" -f bin -o out/NECEHCI.COM "$crate/asm/usbprep.asm"
    build_fixture NECEHCI
elif [ "$variant" = fixture ]; then
    nasm "$stub" -DUSB_EHCI_SYNTH=1 -f bin -o out/NECETST.COM "$crate/asm/usbprep.asm"
    build_fixture NECETST -DUSB_EHCI_SYNTH=1
elif [ "$mode" = 4 ]; then
    nasm -DUSB_EHCI_RUN=1 -DUSB_EHCI_MOUNT=1 -DUSB_EHCI_COEXIST=1 -DUSB_EHCI_SHARED=1 -f bin -o out/SHRFAT.COM "$crate/asm/usbprep.asm"
    nasm -DUSB_RO_FIXTURE=1 -DUSB_RO_FIXTURE_DDB=0xFD0E -f bin -o out/USBSHR.SYS crates/cbprobe/asm/usbdrv.asm
    nasm -f bin -o out/SHRMSE.COM "$crate/asm/usbshared_mouse.asm"
    nasm -f bin -o out/SHRM33.COM "$crate/asm/usbshared_int33.asm"
    nasm -f bin -o out/SHRTEST.COM "$crate/asm/usbshared_m33test.asm"
    nasm -DOLD_OWNER=1 -f bin -o out/SHROLD.COM "$crate/asm/usbshared_m33test.asm"
    python3 scripts/check_asm_purity.py "$crate/asm/usbshared_int33.asm" "$crate/asm/usbshared_m33test.asm"
    build_fixture SHRFAT -DUSB_EHCI_RUN=1 -DUSB_EHCI_MOUNT=1 -DUSB_EHCI_COEXIST=1 -DUSB_EHCI_SHARED=1
elif [ "$mode" = 3 ]; then
    nasm -DUSB_EHCI_RUN=1 -DUSB_EHCI_MOUNT=1 -DUSB_EHCI_COEXIST=1 -f bin -o out/MIXFAT.COM "$crate/asm/usbprep.asm"
    nasm -DUSB_RO_FIXTURE=1 -DUSB_RO_FIXTURE_DDB=0xFD0E -f bin -o out/USBMIX.SYS crates/cbprobe/asm/usbdrv.asm
    build_fixture MIXFAT -DUSB_EHCI_RUN=1 -DUSB_EHCI_MOUNT=1 -DUSB_EHCI_COEXIST=1
elif [ "$mode" = 2 ]; then
    nasm -DUSB_EHCI_RUN=1 -DUSB_EHCI_MOUNT=1 -f bin -o out/EHCFAT.COM "$crate/asm/usbprep.asm"
    nasm -DUSB_RO_FIXTURE=1 -f bin -o out/USBRO.SYS crates/cbprobe/asm/usbdrv.asm
    build_fixture EHCFAT -DUSB_EHCI_RUN=1 -DUSB_EHCI_MOUNT=1
elif [ "$mode" = 1 ]; then
    nasm -DUSB_EHCI_RUN=1 -f bin -o out/EHCSECT.COM "$crate/asm/usbprep.asm"
    build_fixture EHCSECT -DUSB_EHCI_RUN=1
else
    nasm -DUSB_EHCI=1 -f bin -o out/EHCPREP.COM "$crate/asm/usbprep.asm"
    build_fixture EHCPREP
fi
case "${FERRIC_EHCI_TEST_RETENTION:-0}" in
    0) ;;
    1) build_fixture EHCHOLD -DUSB_EHCI_TEST_RETAIN=1 ;;
    *) echo 'invalid EHCI retention build option' >&2; exit 1 ;;
esac
python3 scripts/check_readonly.py "$crate"
sha256sum "out/$image.COM"
