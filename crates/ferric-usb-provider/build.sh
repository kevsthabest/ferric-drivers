#!/bin/sh
# Default inventory, prepare diagnostic, and separate disposable QEMU fixture.
set -eu
cd "$(dirname "$0")/../.."
mkdir -p out
image=USBHOST
case "${FERRIC_USB_PREP:-0}" in
    0) feature=; define=; additional=; keep= ;;
    1|3) feature=prepare-only; define=-DUSB_PREP=1
       if [ "${FERRIC_USB_PREP:-0}" = 3 ]; then
           image=USBNEC; feature=ss2000m-prepare
       fi
       additional="-u usbstand_prepare_once -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_prepare_once --keep-symbol=usbstand_can_unload"
       nasm -f bin -o out/USBPREP.COM crates/ferric-usb-provider/asm/usbprep.asm
       python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/usbprep.asm ;;
    2) image=USBEMU; feature=emulated-ohci; define="-DUSB_PREP=1 -DUSB_EMU=1"
       additional="-u usbstand_emulated_once -u usbstand_emulated_block -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_emulated_once --keep-symbol=usbstand_emulated_block --keep-symbol=usbstand_can_unload"
       nasm -DUSB_EMU=1 -f bin -o out/USBRUN.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_EMU=1 -DUSB_EMU_READ=1 -f bin -o out/USBREAD.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_EMU=1 -DUSB_EMU_MOUNT=1 -f bin -o out/USBFAT.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_EMU=1 -DUSB_EMU_MOUSE=1 -f bin -o out/USBMSE.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_EMU=1 -DUSB_EMU_MOUSE=1 -DUSB_EMU_INT33=1 -f bin -o out/USBM33.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_EMU=1 -DUSB_EMU_MOUSE=1 -DUSB_EMU_INT33=1 -DUSB_EMU_MIX=1 -f bin -o out/USBMIX.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -f bin -o out/M33TEST.COM crates/ferric-usb-provider/asm/m33test.asm
       nasm -DOLD_OWNER=1 -f bin -o out/M33OLD.COM crates/ferric-usb-provider/asm/m33test.asm
       nasm -DUSB_RO_FIXTURE=1 -f bin -o out/USBRO.SYS crates/cbprobe/asm/usbdrv.asm ;;
    4) image=NECENUM; feature=ss2000m-start; define="-DUSB_PREP=1 -DUSB_EMU=1 -DUSB_NEC_START=1"
       additional="-u usbstand_emulated_once -u usbstand_emulated_block -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_emulated_once --keep-symbol=usbstand_emulated_block --keep-symbol=usbstand_can_unload"
       nasm -DUSB_EMU=1 -DUSB_NEC_START=1 -f bin -o out/NECRUN.COM crates/ferric-usb-provider/asm/usbprep.asm ;;
    5) image=NECMIX; feature=ss2000m-mixed; define="-DUSB_PREP=1 -DUSB_EMU=1 -DUSB_NEC_START=1 -DUSB_NEC_MIX=1"
       additional="-u usbstand_emulated_once -u usbstand_emulated_block -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_emulated_once --keep-symbol=usbstand_emulated_block --keep-symbol=usbstand_can_unload"
       nasm -DUSB_EMU=1 -DUSB_NEC_START=1 -DUSB_NEC_MIX=1 -DUSB_EMU_MOUSE=1 -DUSB_EMU_INT33=1 -DUSB_EMU_MIX=1 -f bin -o out/NECMIX.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_RO_FIXTURE=1 -f bin -o out/NECRO.SYS crates/cbprobe/asm/usbdrv.asm
       nasm -DOLD_OWNER=1 -f bin -o out/NECMOLD.COM crates/ferric-usb-provider/asm/m33test.asm ;;
    6) image=NECOBS; feature=ss2000m-observe; define="-DUSB_NEC_OBSERVE=1"
       additional="-u usbstand_nec_observe -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_nec_observe --keep-symbol=usbstand_can_unload"
       nasm -f bin -o out/NECOBS.COM crates/ferric-usb-provider/asm/necobs.asm
       python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/necobs.asm ;;
    7) image=NECFLAG; feature=ss2000m-ownership-flags; define="-DUSB_NEC_OBSERVE=1 -DUSB_NEC_FLAGS=1"
       additional="-u usbstand_nec_observe -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_nec_observe --keep-symbol=usbstand_can_unload"
       nasm -DUSB_NEC_FLAGS=1 -f bin -o out/NECFLAG.COM crates/ferric-usb-provider/asm/necobs.asm
       python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/necobs.asm ;;
    8) image=NECREL; feature=ss2000m-release; define="-DUSB_NEC_OBSERVE=1 -DUSB_NEC_RELEASE=1"
       additional="-u usbstand_nec_release -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_nec_release --keep-symbol=usbstand_can_unload"
       nasm -DUSB_NEC_RELEASE=1 -f bin -o out/NECREL.COM crates/ferric-usb-provider/asm/necobs.asm
       python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/necobs.asm ;;
    9) image=NECNEW; feature=ss2000m-takeover; define="-DUSB_PREP=1 -DUSB_EMU=1 -DUSB_NEC_START=1 -DUSB_NEC_MIX=1 -DUSB_NEC_TAKEOVER=1"
       additional="-u usbstand_emulated_once -u usbstand_emulated_block -u usbstand_can_unload"
       keep="--keep-symbol=usbstand_emulated_once --keep-symbol=usbstand_emulated_block --keep-symbol=usbstand_can_unload"
       nasm $define -DUSB_EMU_MOUSE=1 -DUSB_EMU_INT33=1 -DUSB_EMU_MIX=1 -f bin -o out/NECNEW.COM crates/ferric-usb-provider/asm/usbprep.asm
       nasm -DUSB_RO_FIXTURE=1 -f bin -o out/NECNEW.SYS crates/cbprobe/asm/usbdrv.asm ;;
    10|11|12|13|14|15|16|17|18) image=NECBLK; feature=ss2000m-block
       define="-DUSB_PREP=1 -DUSB_EMU=1 -DUSB_NEC_MIX=1 -DUSB_BLOCK_RO=1"
       if [ "$FERRIC_USB_PREP" = 10 ] || [ "$FERRIC_USB_PREP" = 12 ] || [ "$FERRIC_USB_PREP" = 16 ] || [ "$FERRIC_USB_PREP" = 17 ]; then
           define="$define -DUSB_NEC_START=1 -DUSB_NEC_TAKEOVER=1"
       else
           image=USBBLK; feature=block-readonly
       fi
       if [ "$FERRIC_USB_PREP" = 12 ] || [ "$FERRIC_USB_PREP" = 13 ] || [ "$FERRIC_USB_PREP" = 14 ]; then
           if [ "$FERRIC_USB_PREP" = 12 ]; then
               image=NECFAT; feature=ss2000m-fat-units
           else
               image=USBFATU; feature=fat-units
           fi
           define="$define -DUSB_FAT_UNITS=1"
           if [ "$FERRIC_USB_PREP" = 14 ]; then
               image=USBFRW; feature=fat-write-fixture
               define="$define -DUSB_WRITE_FIXTURE=1"
               nasm -DUSB_FAT_WRITE=1 -f bin -o out/FATRW.SYS crates/ferric-usb-provider/asm/necfat.asm
           fi
           nasm -f bin -o out/NECFAT.SYS crates/ferric-usb-provider/asm/necfat.asm
           nasm -f bin -o out/USBMOUNT.COM crates/ferric-usb-provider/asm/usbmount.asm
           python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/usbmount.asm
           python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/necfat.asm
       fi
       additional="-u usbstand_emulated_once -u usbstand_emulated_block -u usbstand_can_unload -u usbstand_blk_version -u usbstand_blk_info -u usbstand_blk_read"
       keep="--keep-symbol=usbstand_emulated_once --keep-symbol=usbstand_emulated_block --keep-symbol=usbstand_can_unload --keep-symbol=usbstand_blk_version --keep-symbol=usbstand_blk_info --keep-symbol=usbstand_blk_read"
       if [ "$FERRIC_USB_PREP" = 15 ]; then
           image=USBXRW; feature=exfat-dos-fixture
           define="$define -DUSB_FAT_UNITS=1 -DUSB_WRITE_FIXTURE=1 -DUSB_EXFAT_DOS_FIXTURE=1"
           additional="$additional -u usbstand_exfat_commit"
           keep="$keep --keep-symbol=usbstand_exfat_commit"
       fi
       if [ "$FERRIC_USB_PREP" = 16 ] || [ "$FERRIC_USB_PREP" = 17 ] || [ "$FERRIC_USB_PREP" = 18 ]; then
           image=NECFWR; feature=ss2000m-fat-write
           define="$define -DUSB_FAT_UNITS=1 -DUSB_WRITE_FIXTURE=1"
           path=$(mktemp)
           exfat_path=""
           trap 'rm -f "$path" "$exfat_path"' EXIT HUP INT TERM
           if [ -n "${FERRIC_NATIVE_FAT_PIN:-}" ]; then
               test -n "${FERRIC_NATIVE_FAT_PIN_SHA256:-}"
               cp "$FERRIC_NATIVE_FAT_PIN" "$path"
               test "$(wc -c < "$path")" = 1048
               test "$(sha256sum "$path" | cut -d' ' -f1)" = "$FERRIC_NATIVE_FAT_PIN_SHA256"
           else
               # Unbound artifact cannot arm writes on any disk.
               dd if=/dev/zero of="$path" bs=1048 count=1 status=none
           fi
           export FERRIC_NATIVE_FAT_PIN_PATH="$path"
           nasm -DUSB_FAT_WRITE=1 -f bin -o out/NECWRT.SYS crates/ferric-usb-provider/asm/necfat.asm
           if [ "$FERRIC_USB_PREP" = 17 ] || [ "$FERRIC_USB_PREP" = 18 ]; then
               image=NECXWR; feature=ss2000m-exfat-write
               if [ "$FERRIC_USB_PREP" = 18 ]; then
                   image=USBXPN; feature=scoped-exfat-write
               fi
               define="$define -DUSB_EXFAT_DOS_FIXTURE=1 -DUSB_NATIVE_EXFAT_WRITER=1 -DUSB_DOS_MOUSE_V2=1"
               additional="$additional -u usbstand_exfat_commit"
               keep="$keep --keep-symbol=usbstand_exfat_commit"
               exfat_path=$(mktemp)
               if [ -n "${FERRIC_NATIVE_EXFAT_PIN:-}" ]; then
                   test -n "${FERRIC_NATIVE_EXFAT_PIN_SHA256:-}"
                   cp "$FERRIC_NATIVE_EXFAT_PIN" "$exfat_path"
                   test "$(wc -c < "$exfat_path")" = 1048
                   test "$(sha256sum "$exfat_path" | cut -d' ' -f1)" = "$FERRIC_NATIVE_EXFAT_PIN_SHA256"
               else
                   dd if=/dev/zero of="$exfat_path" bs=1048 count=1 status=none
               fi
               export FERRIC_NATIVE_EXFAT_PIN_PATH="$exfat_path"
               nasm -DNATIVE_FAT_WRITER=1 -DNATIVE_EXFAT_WRITER=1 -f bin -o out/USBXWMNT.COM crates/ferric-usb-provider/asm/usbmount.asm
           else
               nasm -DNATIVE_FAT_WRITER=1 -f bin -o out/USBRWMNT.COM crates/ferric-usb-provider/asm/usbmount.asm
           fi
       fi
       nasm $define -DUSB_NEC_START=1 -DUSB_EMU_MOUSE=1 -DUSB_EMU_INT33=1 -DUSB_EMU_MIX=1 -f bin -o "out/$image.COM" crates/ferric-usb-provider/asm/usbprep.asm
       ;;
    *) echo "Invalid USB prepare build mode" >&2; exit 1 ;;
esac
cargo build --release -p ferric-usb-provider --target targets/i386-unknown-none.json ${feature:+--features "$feature"}
# additional and keep contain only fixed argument lists above.
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld -u usbstand_inventory $additional \
    target/i386-unknown-none/release/libferric_usb_provider.a -o out/usbhost_core.o
# Remove names referenced only by garbage-collected controller sections.
objcopy --strip-unneeded --keep-symbol=usbstand_inventory $keep out/usbhost_core.o
python3 scripts/check_386_purity.py --require-code out/usbhost_core.o
if [ "$image" = NECOBS ] || [ "$image" = NECFLAG ]; then
    expected=$(printf '%s\n' usbstand_ehci_commit usbstand_ehci_reserve usbstand_ehci_unmap usbstand_pci_read)
    test "$(nm --undefined-only out/usbhost_core.o | awk '{print $2}' | LC_ALL=C sort)" = "$expected"
elif [ "$image" = NECREL ]; then
    expected=$(printf '%s\n' usbstand_ehci_commit usbstand_ehci_reserve usbstand_ehci_unmap \
        usbstand_fres_claim usbstand_fres_ready usbstand_fres_register \
        usbstand_fres_release usbstand_fres_unregister usbstand_nec_no_competitor \
        usbstand_pci_read)
    test "$(nm --undefined-only out/usbhost_core.o | awk '{print $2}' | LC_ALL=C sort)" = "$expected"
elif [ "$image" = NECNEW ] || [ "$image" = NECBLK ] || [ "$image" = NECFAT ] || [ "$image" = NECFWR ] || [ "$image" = NECXWR ]; then
    for symbol in $(nm --undefined-only out/usbhost_core.o | awk '{print $2}'); do
        case "$symbol" in
          usbstand_ehci_commit|usbstand_ehci_reserve|usbstand_ehci_unmap|usbstand_fres_claim|usbstand_fres_ready|usbstand_fres_register|usbstand_fres_release|usbstand_fres_unregister|usbstand_nec_no_competitor|usbstand_pci_read|usbstand_set_command|usbstand_core_absent|usb_host_port_read8|usb_host_port_write8|usb_host_delay_ms|usb_host_mouse_feed|usb_host_mouse_present) ;;
          *) echo "Unexpected NECNEW dependency: $symbol" >&2; exit 1 ;;
        esac
    done
elif [ "${FERRIC_USB_PREP:-0}" = 0 ]; then
    test "$(nm --undefined-only out/usbhost_core.o | awk '{print $2}')" = usbstand_pci_read
else
    for symbol in $(nm --undefined-only out/usbhost_core.o | awk '{print $2}'); do
        case "$symbol" in
            usbstand_pci_read|usbstand_fres_ready|usbstand_fres_register|usbstand_fres_unregister|usbstand_fres_claim|usbstand_fres_release) ;;
            usbstand_fw_cfg|usbstand_map|usbstand_set_command|usb_host_port_read8|usb_host_port_write8|usb_host_delay_ms|usb_host_mouse_feed|usb_host_mouse_present)
                test "$image" = USBEMU || test "$image" = NECENUM || test "$image" = NECMIX || test "$image" = USBBLK || test "$image" = USBFATU || test "$image" = USBFRW || test "$image" = USBXRW || test "$image" = USBXPN ;;
            usbstand_core_absent) test "$image" = USBBLK || test "$image" = USBFATU || test "$image" = USBFRW || test "$image" = USBXRW || test "$image" = USBXPN ;;
            *) echo "Unexpected prepare dependency: $symbol" >&2; exit 1 ;;
        esac
    done
fi
entries=$(nm --defined-only out/usbhost_core.o | awk '{print $NF}' | grep -E '^gate1_usb_|^gate1_ehci_' || :)
for entry in $entries; do
    case "$image:$entry" in
        USBEMU:gate1_usb_msc_bpb|USBEMU:gate1_usb_msc_read_sec|USBEMU:gate1_usb_msc_media_check|USBEMU:gate1_usb_poll|\
        NECMIX:gate1_usb_msc_bpb|NECMIX:gate1_usb_msc_read_sec|NECMIX:gate1_usb_msc_media_check|NECMIX:gate1_usb_poll|\
        NECNEW:gate1_usb_msc_bpb|NECNEW:gate1_usb_msc_read_sec|NECNEW:gate1_usb_msc_media_check|NECNEW:gate1_usb_poll|\
        NECBLK:gate1_usb_msc_bpb|NECBLK:gate1_usb_msc_read_sec|NECBLK:gate1_usb_msc_media_check|NECBLK:gate1_usb_poll|\
        USBBLK:gate1_usb_msc_bpb|USBBLK:gate1_usb_msc_read_sec|USBBLK:gate1_usb_msc_media_check|USBBLK:gate1_usb_poll|\
        NECFAT:gate1_usb_msc_bpb|NECFAT:gate1_usb_msc_read_sec|NECFAT:gate1_usb_msc_media_check|NECFAT:gate1_usb_poll|\
        USBFATU:gate1_usb_msc_bpb|USBFATU:gate1_usb_msc_read_sec|USBFATU:gate1_usb_msc_media_check|USBFATU:gate1_usb_poll|\
        USBFRW:gate1_usb_msc_bpb|USBFRW:gate1_usb_msc_read_sec|USBFRW:gate1_usb_msc_media_check|USBFRW:gate1_usb_poll|\
        USBFRW:gate1_usb_msc_write_sec|USBFRW:gate1_usb_msc_flush|\
        USBXRW:gate1_usb_msc_bpb|USBXRW:gate1_usb_msc_read_sec|USBXRW:gate1_usb_msc_media_check|USBXRW:gate1_usb_poll|\
        USBXRW:gate1_usb_msc_write_sec|USBXRW:gate1_usb_msc_flush|\
        NECFWR:gate1_usb_msc_bpb|NECFWR:gate1_usb_msc_read_sec|NECFWR:gate1_usb_msc_media_check|NECFWR:gate1_usb_poll|\
        NECFWR:gate1_usb_msc_write_sec|NECFWR:gate1_usb_msc_flush|\
        NECXWR:gate1_usb_msc_bpb|NECXWR:gate1_usb_msc_read_sec|NECXWR:gate1_usb_msc_media_check|NECXWR:gate1_usb_poll|\
        NECXWR:gate1_usb_msc_write_sec|NECXWR:gate1_usb_msc_flush|\
        USBXPN:gate1_usb_msc_bpb|USBXPN:gate1_usb_msc_read_sec|USBXPN:gate1_usb_msc_media_check|USBXPN:gate1_usb_poll|\
        USBXPN:gate1_usb_msc_write_sec|USBXPN:gate1_usb_msc_flush) ;;
        *) echo "Unexpected controller/runtime entry: $entry" >&2; exit 1 ;;
    esac
done
python3 crates/gate1-svc/elf32_to_coff.py out/usbhost_core.o out/usbhost_core.obj
# define is a fixed list from the build mode above.
nasm $define -f win32 -o out/usbhost_stub.obj crates/ferric-usb-provider/asm/usbhost_jlm.asm
nasm -f bin -o out/USBINFO.COM crates/ferric-usb-provider/asm/usbinfo.asm
python3 scripts/check_asm_purity.py crates/ferric-usb-provider/asm/usbhost_jlm.asm crates/ferric-usb-provider/asm/usbinfo.asm
wlink format windows nt dll runtime native file out/usbhost_stub.obj,out/usbhost_core.obj \
    name "out/$image.DLL" option start=DllMain,quiet export _ddb.1
python3 - "$image" <<'PY'
from pathlib import Path
import struct, sys
image = Path("out") / sys.argv[1]
b = bytearray(image.with_suffix(".DLL").read_bytes())
o = struct.unpack_from("<I", b, 60)[0]
assert b[o:o+4] == b"PE\x00\x00"
b[o:o+4] = b"PX\x00\x00"
# Fixed PE timestamp from the pinned build environment, zero outside it.
import os
struct.pack_into("<I", b, o + 8, int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
image.with_suffix(".JLM").write_bytes(b)
PY
# Exclude only the unavailable-on-hardware writer fixture from the source
# scan. Every non-writer output is separately verified after linking.
find crates/ferric-usb-provider -type f \( -name '*.rs' -o -name '*.asm' \) \
    ! -name fat_write_fixture.rs -exec python3 scripts/check_readonly.py {} +
if [ "$image" != USBFRW ] && [ "$image" != USBXRW ] && [ "$image" != NECFWR ] && [ "$image" != NECXWR ] && [ "$image" != USBXPN ]; then
    python3 scripts/check_readonly.py --disasm "out/$image.DLL"
fi
sha256sum "out/$image.JLM" out/USBINFO.COM
