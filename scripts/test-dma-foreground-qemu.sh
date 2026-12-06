#!/bin/sh
# Simulated engine with the real sequencer: disposable floppy, no NIC or hardware backend.
set -eu
cd "$(dirname "$0")/.."
case "$#:${1:-}" in
    0:) export_rsdp=0 ;;
    1:--rsdp-artifact) export_rsdp=1 ;;
    *) echo "Usage: $0 [--rsdp-artifact]" >&2; exit 2 ;;
esac
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
fetch() {
    if [ -n "${VCPI_INPUT_DIR:-}" ] && [ -f "$VCPI_INPUT_DIR/$2" ]; then
        cp "$VCPI_INPUT_DIR/$2" "$tmp/$2"
    else
        curl -fsSL --max-time 30 --retry 2 "$1" -o "$tmp/$2"
    fi
    printf '%s  %s\n' "$3" "$tmp/$2" | sha256sum -c -
}
fetch https://github.com/FDOS/kernel/releases/download/ke2046/ke2046_386f32.zip kernel.zip 9305ba9140c6ab0287612b5898c250756c6c6953204c3bda802b39ef853d372c
fetch https://github.com/FDOS/kernel/releases/download/ke2046/ke2046s.zip source.zip 0ea71c9276aba7e1e371f42e8e17d4e9223ac4bedeacccce3ee700fc2866c5e3
fetch https://github.com/FDOS/freecom/releases/download/com086/English.zip command.zip 42093a00286f66bf922eebd8204a3b74b429f4c6973cd960ae1ab52ce80b4bd5
fetch https://github.com/Baron-von-Riedesel/Jemm/releases/download/v5.87/JemmB_v587.zip jemm.zip 2584e43d02b5ebfaecd1ecd734a8b79ebef37b7df54e211190aa29e6b469f073
sh fixtures/ath5k-dma-foreground/build.sh "$tmp/module"
nasm -f bin fixtures/ath5k-acpi/rsdp.asm -o "$tmp/RSDP.COM"
nasm -f bin -DSIMULATE_SECOND_WINDOW fixtures/ath5k-acpi/rsdp.asm -o "$tmp/RSDPDUP.COM"
python3 - "$tmp" <<'PY'
import sys, zipfile
from pathlib import Path

root = Path(sys.argv[1])
for archive, suffix, out in [
    ("kernel.zip", "kernel.sys", "KERNEL.SYS"),
    ("source.zip", "boot/boot.asm", "boot.asm"),
    ("source.zip", "boot/magic.mac", "magic.mac"),
    ("command.zip", "plainedt/command.com", "COMMAND.COM"),
    ("jemm.zip", "jemmex.exe", "JEMMEX.EXE"),
    ("jemm.zip", "jload.exe", "JLOAD.EXE"),
]:
    with zipfile.ZipFile(root / archive) as z:
        names = [n for n in z.namelist() if n.lower() == suffix]
        name, = names or [n for n in z.namelist() if n.lower().endswith("/" + suffix)]
        (root / out).write_bytes(z.read(name))
PY
(cd "$tmp"; nasm -f bin -dISFAT12 boot.asm -o boot.bin)
for entry in 'PASSVM 0x10' 'FAILVM 0x11'; do
    set -- $entry
    printf 'bits 16\norg 0x100\nmov dx,0xf4\nmov al,%s\nout dx,al\n' "$2" >"$tmp/exit.asm"
    nasm -f bin "$tmp/exit.asm" -o "$tmp/$1.COM"
done
truncate -s 1474560 "$tmp/base.img"
mkfs.fat -F 12 -n FDCLOG "$tmp/base.img" >/dev/null
python3 - "$tmp" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
boot = (root / "boot.bin").read_bytes()
assert len(boot) == 512
with (root / "base.img").open("r+b") as image:
    sector = bytearray(image.read(512))
    sector[:3], sector[62:], sector[0x24] = boot[:3], boot[62:], 0
    image.seek(0)
    image.write(sector)
PY
printf 'DEVICE=JEMMEX.EXE NOEMS D=64\r\nFILES=20\r\nBUFFERS=10\r\nSHELL=COMMAND.COM /P\r\n' >"$tmp/CONFIG.SYS"
mcopy -i "$tmp/base.img" "$tmp/KERNEL.SYS" "$tmp/COMMAND.COM" "$tmp/CONFIG.SYS" \
    "$tmp/JEMMEX.EXE" "$tmp/JLOAD.EXE" "$tmp/module/FGREH.JLM" "$tmp/PASSVM.COM" "$tmp/FAILVM.COM" ::/
for mode in good bad skip wrap late boot runid map rsdp rsdpdup; do
    image="$tmp/$mode.img"
    cp "$tmp/base.img" "$image"
    case "$mode" in
        good) program=FGRUN; expected=0 ;;
        bad) program=FGBAD; expected=20 ;;
        skip) program=FGSKIP; expected=20 ;;
        wrap) program=FGWRAP; expected=20 ;;
        late) program=FGLATE; expected=20 ;;
        boot) program=FGBOOT; expected=20 ;;
        runid) program=FGID; expected=20 ;;
        map) program=FGMAP; expected=20 ;;
        rsdp) program=RSDP; expected=0 ;;
        rsdpdup) program=RSDPDUP; expected=23 ;;
    esac
    case "$mode" in
        rsdp*) mcopy -i "$image" "$tmp/$program.COM" ::/ ;;
        *) mcopy -i "$image" "$tmp/module/$program.COM" ::/ ;;
    esac
    {
        printf '@ECHO OFF\r\n'
        case "$mode" in
            rsdp*) ;;
            *) printf 'JLOAD FGREH.JLM >LOAD.LOG\r\nIF ERRORLEVEL 1 GOTO FAIL\r\n' ;;
        esac
        printf '%s\r\n' "$program"
        printf 'IF ERRORLEVEL %s GOTO FAIL\r\nIF NOT ERRORLEVEL %s GOTO FAIL\r\n' "$((expected+1))" "$expected"
        if [ "$mode" = good ] || [ "$mode" = rsdp ]; then
            printf '%s\r\nIF ERRORLEVEL 22 GOTO FAIL\r\nIF NOT ERRORLEVEL 21 GOTO FAIL\r\n' "$program"
        fi
        if [ "$mode" = rsdpdup ]; then
            printf 'IF EXIST RSDP.BIN GOTO FAIL\r\n'
        fi
        printf 'PASSVM\r\n:FAIL\r\nFAILVM\r\n'
    } >"$tmp/AUTOEXEC.BAT"
    mcopy -i "$image" "$tmp/AUTOEXEC.BAT" ::/
    rc=0
    timeout 25 "${QEMU_SYSTEM_I386:-qemu-system-i386}" -machine pc,accel=tcg -m 16 -boot a \
        -drive "file=$image,format=raw,if=floppy" -nic none -vga none -display none -serial none \
        -monitor none -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04 || rc=$?
    if [ "$rc" -ne 33 ]; then
        echo "QEMU $mode: unexpected exit $rc" >&2
        mtype -i "$image" ::LOAD.LOG >&2 || :
        if mcopy -i "$image" ::FGLOG.BIN "$tmp/failure.log" 2>/dev/null; then
            echo "Checkpoint prefix: $(wc -c <"$tmp/failure.log") bytes" >&2
        fi
        exit 1
    fi
    case "$mode" in
        rsdp) mcopy -i "$image" ::RSDP.BIN "$tmp/rsdp.log" ;;
        rsdpdup) ;;
        *) mcopy -i "$image" ::FGLOG.BIN "$tmp/$mode.log" ;;
    esac
done
python3 - "$tmp" <<'PY'
import hashlib, sys
from pathlib import Path
from scripts.check_dma_transfer_log import validate_transfer_log
from scripts.check_rsdp_capture import inspect_rsdp

root = Path(sys.argv[1])
read = lambda mode: (root / f"{mode}.log").read_bytes()
good = read("good")
pins = dict(boot="01" * 16, run="02" * 16, map_digest="04" * 32)
# In this no-network VM smoke the extracted floppy is the independent evidence source.
assert len(validate_transfer_log(good, digest=hashlib.sha256(good).hexdigest(),
                                 terminal_exit_code=0, **pins)) == 10
for mode, length in [("bad", 76), ("skip", 76), ("wrap", 0), ("late", 760),
                     ("boot", 0), ("runid", 0), ("map", 0)]:
    log = read(mode)
    assert len(log) == length, (mode, len(log))
    digest = hashlib.sha256(log).hexdigest()
    if mode == "late":
        # The bytes alone are complete; only the true refusal distinguishes them.
        assert len(validate_transfer_log(log, digest=digest, terminal_exit_code=0, **pins)) == 10
    try:
        validate_transfer_log(log, digest=digest,
                              terminal_exit_code=20 if mode == "late" else 0, **pins)
    except ValueError:
        continue
    raise SystemExit(f"{mode} incorrectly validated")
print("QEMU FreeDOS/Jemm: real sequencer and simulated engine passed ten committed records, replay, bad/missing/final echo, wrong boot/run/map, and wrapped-buffer cases.")
pointer = read("rsdp")
info = inspect_rsdp(pointer, hashlib.sha256(pointer).hexdigest())
print(f"QEMU SeaBIOS: read-only ACPI root pointer revision {info['revision']} captured; replay and simulated additional-window hit refused.")
print("Simulated engine only; no physical storage, NIC or DMA evidence.")
PY
if [ "$export_rsdp" -eq 1 ]; then
    mkdir -p out
    # No stale directory or normal driver output can be overwritten.
    mkdir out/acpi-rsdp
    cp "$tmp/RSDP.COM" out/acpi-rsdp/
    (cd out/acpi-rsdp && sha256sum RSDP.COM > SHA256SUMS)
fi
