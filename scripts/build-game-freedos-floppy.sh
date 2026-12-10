#!/bin/sh
# Build an isolated BIOS-bootable FreeDOS floppy for hardware-free tests.
set -eu
if [ "$#" -ne 1 ]; then
    echo "Usage: sh scripts/build-freedos-qemu-floppy.sh OUTPUT.img" >&2
    exit 2
fi
dest=$1
freedos=${FERRIC_FREEDOS_DIR:-/opt/freedos}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
# Also check the inputs when building outside the pinned container.
(
    cd "$freedos"
    sha256sum -c <<'SHA'
fc74a98b51fc10119ea2e52554915d6a405eebdb58f44b03109b952f10835c21  command.com
b9b9f7a5236973b386506dde69aef13c626deec74f0dc596ca465e5f083e7db7  jemm/JEMMEX.EXE
26b56ec457d21b916a3e851e7221618379a7ea41a8a7fbb6871807f7c77a94e7  jemm/JLOAD.EXE
SHA
)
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
mkfs.fat -F 12 -n FREEDOS "$tmp/base.img" >/dev/null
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
mcopy -i "$tmp/base.img" "$freedos/command.com" ::/COMMAND.COM
mcopy -i "$tmp/base.img" "$freedos/jemm/JEMMEX.EXE" "$freedos/jemm/JLOAD.EXE" ::/
# Clients supply CONFIG.SYS and AUTOEXEC.BAT on their own working copy.
cp "$tmp/base.img" "$dest"
