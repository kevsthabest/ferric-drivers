#!/bin/sh
# RAM-only FreeDOS ACPI root-pointer diagnostic, outside shipping driver outputs.
set -eu
cd "$(dirname "$0")/.."
[ "$#" -eq 1 ] || { echo "Usage: $0 NEW_OUTPUT_DIRECTORY" >&2; exit 2; }
mkdir "$1"
out="$(cd "$1"; pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
fetch() {
    curl -fsSL --max-time 60 --retry 2 "$1" -o "$tmp/$2"
    printf '%s  %s\n' "$3" "$tmp/$2" | sha256sum -c -
}
fetch https://github.com/FDOS/kernel/releases/download/ke2046/ke2046_386f32.zip kernel.zip 9305ba9140c6ab0287612b5898c250756c6c6953204c3bda802b39ef853d372c
fetch https://github.com/FDOS/kernel/releases/download/ke2046/ke2046s.zip FreeDOS-kernel-2046-source.zip 0ea71c9276aba7e1e371f42e8e17d4e9223ac4bedeacccce3ee700fc2866c5e3
fetch https://github.com/FDOS/freecom/releases/download/com086/English.zip command.zip 42093a00286f66bf922eebd8204a3b74b429f4c6973cd960ae1ab52ce80b4bd5
fetch https://github.com/FDOS/freecom/releases/download/com086/freecom-source.zip FreeCOM-0.86-source.zip 4d9365772efc54fe5bd4bc48a27bcbb7041e71791af36dd0621ef4c8a34cc1d3
python3 - "$tmp" <<'PY'
from pathlib import Path
import sys, zipfile
root = Path(sys.argv[1])
for archive, suffix, filename in (
    ("kernel.zip", "kernel.sys", "KERNEL.SYS"),
    ("FreeDOS-kernel-2046-source.zip", "boot/boot.asm", "boot.asm"),
    ("FreeDOS-kernel-2046-source.zip", "boot/magic.mac", "magic.mac"),
    ("command.zip", "plainedt/command.com", "COMMAND.COM"),
):
    with zipfile.ZipFile(root / archive) as z:
        member, = [n for n in z.namelist() if n.lower() == suffix or n.lower().endswith("/" + suffix)]
        (root / filename).write_bytes(z.read(member))
PY
(cd "$tmp"; nasm -f bin -dISFAT12 boot.asm -o boot.bin)
nasm -f bin fixtures/ath5k-acpi/rsdp.asm -o "$tmp/RSDP.COM"
printf '%s  %s\n' c91953dd21a277d70d4b7959c149a585221cecf6cc6f559fdf195c271ed38705 "$tmp/RSDP.COM" | sha256sum -c -
truncate -s 1474560 "$tmp/RSDPLIVE.IMG"
mkfs.fat --invariant -F 12 -n RSDPLIVE "$tmp/RSDPLIVE.IMG" >/dev/null
python3 - "$tmp" <<'PY'
from pathlib import Path
import sys
root = Path(sys.argv[1])
boot = (root / "boot.bin").read_bytes()
if len(boot) != 512 or boot[-2:] != b"\x55\xaa":
    raise SystemExit("invalid FAT12 boot sector")
with (root / "RSDPLIVE.IMG").open("r+b") as image:
    sector = bytearray(image.read(512))
    sector[:3], sector[62:], sector[0x24] = boot[:3], boot[62:], 0
    image.seek(0)
    image.write(sector)
PY
printf 'FILES=16\r\nBUFFERS=8\r\nSHELL=A:\\COMMAND.COM /P\r\n' >"$tmp/CONFIG.SYS"
printf '@ECHO OFF\r\nPROMPT $P$G\r\nECHO RSDP LIVE READY - RAM FLOPPY ONLY\r\nECHO Nothing has been captured. Type RUNRSDP to capture to A:.\r\n' >"$tmp/AUTOEXEC.BAT"
printf '%s\r\n' '@ECHO OFF' 'A:' 'CD \' 'A:\RSDP.COM' 'IF ERRORLEVEL 24 GOTO FAILED' 'IF ERRORLEVEL 23 GOTO LAYOUT' 'IF ERRORLEVEL 22 GOTO FAILED' 'IF ERRORLEVEL 21 GOTO EXISTS' 'IF ERRORLEVEL 1 GOTO FAILED' 'IF NOT EXIST A:\RSDP.BIN GOTO FAILED' 'ECHO RSDP CAPTURE SAVED IN RAM' 'GOTO END' ':EXISTS' 'ECHO EXISTING RSDP CAPTURE NOT REPLACED' 'GOTO END' ':LAYOUT' 'IF EXIST A:\RSDP.BIN GOTO FAILED' 'ECHO RSDP BIOS LAYOUT REFUSED - NO FILE' 'GOTO END' ':FAILED' 'ECHO RSDP CAPTURE REFUSED' ':END' >"$tmp/RUNRSDP.BAT"
TZ=UTC touch -t 202001010000 "$tmp/"*.COM "$tmp/"*.SYS "$tmp/"*.BAT
mcopy -m -i "$tmp/RSDPLIVE.IMG" "$tmp/KERNEL.SYS" "$tmp/COMMAND.COM" "$tmp/CONFIG.SYS" "$tmp/AUTOEXEC.BAT" "$tmp/RUNRSDP.BAT" "$tmp/RSDP.COM" ::/
mcopy -i "$tmp/RSDPLIVE.IMG" ::RSDP.COM "$tmp/readback.com"
cmp "$tmp/RSDP.COM" "$tmp/readback.com"
cp "$tmp/RSDPLIVE.IMG" "$tmp/FreeDOS-kernel-2046-source.zip" "$tmp/FreeCOM-0.86-source.zip" "$out/"
cat >"$out/PXELINUX-MENU.txt" <<'MENU'
LABEL ferric-rsdp-live
    MENU LABEL FreeDOS ACPI pointer diagnostic (RAM only)
    KERNEL memdisk
    INITRD RSDPLIVE.IMG
    APPEND floppy raw
MENU
cp docs/rsdp-pxe-live.md "$out/README.md"
(cd "$out"; sha256sum RSDPLIVE.IMG PXELINUX-MENU.txt README.md FreeDOS-kernel-2046-source.zip FreeCOM-0.86-source.zip > SHA256SUMS)
