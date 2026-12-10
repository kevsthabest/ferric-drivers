#!/bin/sh
# Run after building USBHOST/USBINFO and the legacy core for the negative case.
# Upstream FreeDOS inputs are pinned; nothing from the private DOS repo needed.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p out/usbhost-qemu
curl -fsSL https://github.com/FDOS/kernel/releases/download/ke2046/ke2046_386f32.zip -o "$tmp/kernel.zip"
echo "9305ba9140c6ab0287612b5898c250756c6c6953204c3bda802b39ef853d372c  $tmp/kernel.zip" | sha256sum -c -
curl -fsSL https://github.com/FDOS/kernel/releases/download/ke2046/ke2046s.zip -o "$tmp/source.zip"
echo "0ea71c9276aba7e1e371f42e8e17d4e9223ac4bedeacccce3ee700fc2866c5e3  $tmp/source.zip" | sha256sum -c -
python3 - "$tmp" <<'PY'
import sys, zipfile
from pathlib import Path
p = Path(sys.argv[1])
for archive, name, dest in [
    ("kernel.zip", "kernel.sys", "KERNEL.SYS"),
    ("source.zip", "boot/boot.asm", "boot.asm"),
    ("source.zip", "boot/magic.mac", "magic.mac"),
]:
    with zipfile.ZipFile(p / archive) as z:
        names = [n for n in z.namelist() if n.lower().endswith("/" + name)]
        if len(names) != 1:
            raise SystemExit(f"{archive}: expected unique {name}, found {names}")
        (p / dest).write_bytes(z.read(names[0]))
PY
(cd "$tmp"; nasm -f bin -dISFAT12 boot.asm -o boot.bin)
dd if=/dev/zero of="$tmp/base.img" bs=512 count=2880 status=none
mkfs.fat -F 12 -n USBHOST "$tmp/base.img" >/dev/null
python3 - "$tmp/base.img" "$tmp/boot.bin" <<'PY'
from pathlib import Path
import sys
image, boot = map(Path, sys.argv[1:])
b = boot.read_bytes()
assert len(b) == 512
with image.open("r+b") as f:
    sector = bytearray(f.read(512))
    sector[:3] = b[:3]
    sector[62:] = b[62:]
    sector[0x24] = 0
    f.seek(0)
    f.write(sector)
PY
mcopy -i "$tmp/base.img" "$tmp/KERNEL.SYS" ::/KERNEL.SYS
freedos="${FERRIC_USB_FREEDOS_DIR:-/opt/freedos}"
mcopy -i "$tmp/base.img" "$freedos/command.com" ::/COMMAND.COM
mcopy -i "$tmp/base.img" "$freedos/jemm/JEMMEX.EXE" "$freedos/jemm/JLOAD.EXE" ::/
printf 'DEVICE=JEMMEX.EXE NOEMS D=64\r\nFILES=20\r\nBUFFERS=10\r\nLASTDRIVE=E\r\nSHELL=COMMAND.COM /P\r\n' > "$tmp/CONFIG.SYS"
mcopy -i "$tmp/base.img" "$tmp/CONFIG.SYS" ::/
# Reuse the same pinned DOS/Jemm boot image in the standalone EHCI suites.
# Nothing from a driver artifact has been staged at this point.
if [ -n "${FERRIC_USB_BASE_IMAGE_OUT:-}" ]; then
    cp "$tmp/base.img" "$FERRIC_USB_BASE_IMAGE_OUT"
    exit 0
fi
if [ "${FERRIC_USB_EXFAT_COPY:-0}" = 1 ]; then
    case "${FERRIC_USB_PREP:-0}" in
        15) provider=USBXRW; redir=EXFATWR; install=EXWRDIR ;;
        18) provider=USBXPN; redir=EXFATNX; install=EXNWRDIR
            mcopy -i "$tmp/base.img" out/NTFSNX.JLM out/NXREDIR.COM out/USBXWMNT.COM out/NECWRT.SYS ::/
            curl -fsSL https://raw.githubusercontent.com/FDOS/devload/7f1f0877972dea3ec1d8b6d9d3473e46cba44608/devload.asm -o "$tmp/devload.asm"
            echo "79f79e4bd9a485675b28731de41163421000c281777d78c29292159a57ca5e70  $tmp/devload.asm" | sha256sum -c -
            nasm -f bin -o "$tmp/DEVLOAD.COM" "$tmp/devload.asm"
            nasm -DDRIVE_LETTER=69 -f bin -o "$tmp/NROCHK.COM" scripts/ntfs-redir-refusal.asm
            nasm -f bin -o "$tmp/M33TEST.COM" scripts/scoped-usb-mouse-qemu.asm
            mcopy -i "$tmp/base.img" "$tmp/DEVLOAD.COM" "$tmp/NROCHK.COM" "$tmp/M33TEST.COM" ::/ ;;
        *) exit 2 ;;
    esac
    python3 - "$tmp" <<'PYDATA'
from pathlib import Path
import sys
root = Path(sys.argv[1])
(root / "INPUT.BIN").write_bytes(bytes(((i * 29) ^ (i >> 2)) & 255 for i in range(11001)))
(root / "SECOND.SAV").write_bytes(bytes(((i * 23 + 17) ^ (i >> 4)) & 255 for i in range(6357)))
PYDATA
    nasm -f bin -o "$tmp/XCLOSE.COM" scripts/exfat-copy-close-refusal.asm
    nasm -DOVERSIZE_TEST=1 -f bin -o "$tmp/XOVER.COM" scripts/exfat-copy-close-refusal.asm
    nasm -DDUPLICATE_TEST=1 -f bin -o "$tmp/XDUP.COM" scripts/exfat-copy-close-refusal.asm
    mcopy -i "$tmp/base.img" "$tmp/INPUT.BIN" "$tmp/SECOND.SAV" "$tmp/XCLOSE.COM" "$tmp/XOVER.COM" "$tmp/XDUP.COM" "out/$provider.JLM" "out/$provider.COM" "out/$redir.JLM" "out/$install.COM" ::/
    mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
    python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --mixed-exfat-copy
    exit 0
fi
if [ "${FERRIC_USB_EXFAT_WRITE:-0}" = 1 ]; then
    test "${FERRIC_USB_PREP:-0}" = 14
    nasm -f bin -o "$tmp/EXFATWRT.COM" scripts/exfat-write-fixture.asm
    nasm -DDRIVE_LETTER=68 -DEXFAT_FIXTURE=1 -f bin -o "$tmp/DROCHK.COM" scripts/ntfs-redir-refusal.asm
    mcopy -i "$tmp/base.img" "$tmp/EXFATWRT.COM" "$tmp/DROCHK.COM" out/USBFRW.JLM out/USBFRW.COM out/EXFATRO.JLM out/EREDIR.COM ::/
    mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
    python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --mixed-exfat-write
    exit 0
fi
if [ "${FERRIC_USB_MIXED_MOUNT:-0}" = 1 ]; then
    case "${FERRIC_USB_PREP:-0}" in
        13) mcopy -i "$tmp/base.img" out/USBFATU.JLM out/USBFATU.COM out/NECFAT.SYS out/USBMOUNT.COM ::/ ;;
        14) mcopy -i "$tmp/base.img" out/USBFRW.JLM out/USBFRW.COM out/FATRW.SYS out/USBMOUNT.COM ::/ ;;
        *) exit 2 ;;
    esac
    mcopy -i "$tmp/base.img" out/NTFSRED.JLM out/NREDIR.COM out/EXFATRO.JLM out/EREDIR.COM ::/
    mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
    curl -fsSL https://raw.githubusercontent.com/FDOS/devload/7f1f0877972dea3ec1d8b6d9d3473e46cba44608/devload.asm -o "$tmp/devload.asm"
    echo "79f79e4bd9a485675b28731de41163421000c281777d78c29292159a57ca5e70  $tmp/devload.asm" | sha256sum -c -
    nasm -f bin -o "$tmp/DEVLOAD.COM" "$tmp/devload.asm"
    nasm -f bin -o "$tmp/WRPROBE.COM" scripts/ehci-fat-write-refusal.asm
    nasm -DDRIVE_LETTER=68 -DEXFAT_FIXTURE=1 -f bin -o "$tmp/DROCHK.COM" scripts/ntfs-redir-refusal.asm
    nasm -DDRIVE_LETTER=69 -f bin -o "$tmp/EROCHK.COM" scripts/ntfs-redir-refusal.asm
    mcopy -i "$tmp/base.img" "$tmp/DEVLOAD.COM" "$tmp/WRPROBE.COM" "$tmp/DROCHK.COM" "$tmp/EROCHK.COM" ::/
    FERRIC_USB_MIXED_DIR="${FERRIC_USB_MIXED_DIR:?prepared mixed media}" python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --mixed-mount
    exit 0
fi
if [ "${FERRIC_USB_EXFAT_REDIR:-0}" = 1 ]; then
    test "${FERRIC_USB_PREP:-0}" = 11
    mcopy -i "$tmp/base.img" out/USBBLK.JLM out/USBBLK.COM out/EXFATRO.JLM out/EREDIR.COM ::/
    mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
    nasm -DEXFAT_FIXTURE=1 -f bin -o "$tmp/EROCHK.COM" scripts/ntfs-redir-refusal.asm
    nasm -f bin -o "$tmp/XREDIR.COM" crates/cbprobe/asm/xredir.asm
    mcopy -i "$tmp/base.img" "$tmp/EROCHK.COM" "$tmp/XREDIR.COM" ::/
    mkdir "$tmp/exfat"
    python3 scripts/build-usb-exfat-fixture.py "$tmp/exfat/mbr.img" --style mbr
    python3 scripts/build-usb-exfat-fixture.py "$tmp/exfat/gpt.img" --style gpt
    FERRIC_USB_EXFAT_DIR="$tmp/exfat" python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --exfat-redir
    exit 0
fi
if [ "${FERRIC_USB_NTFS_REDIR:-0}" = 1 ]; then
    test "${FERRIC_USB_PREP:-0}" = 11
    mcopy -i "$tmp/base.img" out/USBBLK.JLM out/USBBLK.COM out/NTFSRED.JLM out/NREDIR.COM ::/
    mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
    nasm -f bin -o "$tmp/NROTEST.COM" scripts/ntfs-redir-refusal.asm
    mcopy -i "$tmp/base.img" "$tmp/NROTEST.COM" ::/
    python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ntfs-redir
    exit 0
fi
mcopy -i "$tmp/base.img" out/USBINFO.COM ::/
case "${FERRIC_USB_PREP:-0}" in
0|1)
    mcopy -i "$tmp/base.img" out/USBHOST.JLM out/FERRIC.JLM ::/ ;;
esac
case "${FERRIC_USB_PREP:-0}" in
    1) mcopy -i "$tmp/base.img" out/USBPREP.COM ::/
       mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
       if [ -n "${FERRIC_USB_IDLE_BIOS:-}" ]; then
           nasm -f bin crates/cbprobe/asm/usbprobe.asm -o "$tmp/USBPROBE.COM"
           mcopy -i "$tmp/base.img" "$tmp/USBPROBE.COM" ::/
       fi
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --prepare ;;
    2) mcopy -i "$tmp/base.img" out/USBEMU.JLM out/USBRUN.COM out/USBREAD.COM out/USBFAT.COM out/USBRO.SYS out/USBMSE.COM out/USBM33.COM out/USBMIX.COM out/M33TEST.COM out/M33OLD.COM ::/
       mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --emulated ;;
    3) mcopy -i "$tmp/base.img" out/USBNEC.JLM out/USBPREP.COM ::/
       mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m ;;
    4) mcopy -i "$tmp/base.img" out/NECENUM.JLM out/NECRUN.COM ::/
       mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-start ;;
    5) mcopy -i "$tmp/base.img" out/NECMIX.JLM out/NECMIX.COM out/NECMOLD.COM ::/
       mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-mixed ;;
    6) mcopy -i "$tmp/base.img" out/NECOBS.JLM out/NECOBS.COM ::/
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-observe ;;
    7) mcopy -i "$tmp/base.img" out/NECFLAG.JLM out/NECFLAG.COM ::/
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-flags ;;
    8) mcopy -i "$tmp/base.img" out/NECREL.JLM out/NECREL.COM out/NECFLAG.COM ::/
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-release ;;
    9) mcopy -i "$tmp/base.img" out/NECNEW.JLM out/NECNEW.COM out/NECMIX.COM ::/
       mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
       python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-takeover ;;
    10) mcopy -i "$tmp/base.img" out/NECBLK.JLM out/NECBLK.COM out/NECMIX.JLM out/NECNEW.COM out/NTFSUSB.JLM out/NTFSCHK.COM ::/
        mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
        python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --ss2000m-block ;;
    13) mcopy -i "$tmp/base.img" out/USBFATU.JLM out/USBFATU.COM out/NECFAT.SYS ::/
        mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
        curl -fsSL https://raw.githubusercontent.com/FDOS/devload/7f1f0877972dea3ec1d8b6d9d3473e46cba44608/devload.asm -o "$tmp/devload.asm"
        echo "79f79e4bd9a485675b28731de41163421000c281777d78c29292159a57ca5e70  $tmp/devload.asm" | sha256sum -c -
        nasm -f bin -o "$tmp/DEVLOAD.COM" "$tmp/devload.asm"
        nasm -f bin -o "$tmp/WRPROBE.COM" scripts/ehci-fat-write-refusal.asm
        mcopy -i "$tmp/base.img" "$tmp/DEVLOAD.COM" "$tmp/WRPROBE.COM" ::/
        mkdir "$tmp/fat"
        python3 scripts/build-usb-fat-units-fixture.py "$tmp/fat/mbr.img" --style mbr
        python3 scripts/build-usb-fat-units-fixture.py "$tmp/fat/gpt.img" --style gpt
        FERRIC_USB_FAT_UNITS_DIR="$tmp/fat" python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --fat-units ;;
    11) mcopy -i "$tmp/base.img" out/USBBLK.JLM out/USBBLK.COM out/NTFSUSB.JLM out/NTFSCHK.COM out/M33TEST.COM ::/
        mcopy -i "$tmp/base.img" out/PREPFRES.JLM ::/FRES.JLM
        python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu --emulated-ntfs ;;
    *) python3 scripts/usbhost-probe-qemu.py "$tmp/base.img" out/usbhost-qemu ;;
esac
