#!/bin/sh
# Synthetic checkpoint sink only, disposable floppy, no NIC and no driver load.
set -eu
cd "$(dirname "$0")/.."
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
python3 - "$tmp" <<'PY'
import sys, zipfile
from pathlib import Path
from scripts.test_check_dma_transfer_log import TransferLogTests

root = Path(sys.argv[1])
for archive, suffix, out in [
    ("kernel.zip", "kernel.sys", "KERNEL.SYS"),
    ("source.zip", "boot/boot.asm", "boot.asm"),
    ("source.zip", "boot/magic.mac", "magic.mac"),
    ("command.zip", "plainedt/command.com", "COMMAND.COM"),
]:
    with zipfile.ZipFile(root / archive) as z:
        names = [n for n in z.namelist() if n.lower() == suffix]
        name, = names or [n for n in z.namelist() if n.lower().endswith("/" + suffix)]
        (root / out).write_bytes(z.read(name))
good = TransferLogTests().make()
for mode, blob in [("good", good), ("short", good[:100]), ("oversize", good + b"X"),
                   ("full", good), ("commit", good)]:
    (root / f"{mode}.input").write_bytes(blob)
PY
(cd "$tmp"; nasm -f bin -dISFAT12 boot.asm -o boot.bin)
nasm -f bin fixtures/ath5k-dma-log/log-rehearsal.asm -o "$tmp/FDCLOG.COM"
nasm -f bin -DTEST_COMMIT_FAILURE fixtures/ath5k-dma-log/log-rehearsal.asm -o "$tmp/FDCFAIL.COM"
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
printf 'FILES=20\r\nBUFFERS=10\r\nSHELL=COMMAND.COM /P\r\n' >"$tmp/CONFIG.SYS"
mcopy -i "$tmp/base.img" "$tmp/KERNEL.SYS" "$tmp/COMMAND.COM" "$tmp/CONFIG.SYS" \
    "$tmp/FDCLOG.COM" "$tmp/PASSVM.COM" "$tmp/FAILVM.COM" ::/
for mode in good short oversize full commit; do
    image="$tmp/$mode.img"
    cp "$tmp/base.img" "$image"
    mcopy -i "$image" "$tmp/$mode.input" ::FDCIN.BIN
    program=FDCLOG
    case "$mode" in
        good) expected=0 ;;
        short|oversize) expected=20 ;;
        full) expected=22 ;;
        commit)
            expected=23
            mcopy -i "$image" "$tmp/FDCFAIL.COM" ::/
            program=FDCFAIL ;;
    esac
    {
        printf '@ECHO OFF\r\n%s\r\n' "$program"
        printf 'IF ERRORLEVEL %s GOTO FAIL\r\nIF NOT ERRORLEVEL %s GOTO FAIL\r\n' "$((expected+1))" "$expected"
        if [ "$mode" = good ]; then
            printf 'FDCLOG\r\nIF ERRORLEVEL 22 GOTO FAIL\r\nIF NOT ERRORLEVEL 21 GOTO FAIL\r\n'
        fi
        printf 'PASSVM\r\n:FAIL\r\nFAILVM\r\n'
    } >"$tmp/AUTOEXEC.BAT"
    mcopy -i "$image" "$tmp/AUTOEXEC.BAT" ::/
    if [ "$mode" = full ]; then
        # Leave just one cluster for the 760-byte log.
        free=$(LC_ALL=C mdir -i "$image" :: | awk '/bytes free/{gsub(/[^0-9]/,""); print +$0}')
        test "$free" -gt 512
        truncate -s "$((free-512))" "$tmp/FILL.BIN"
        mcopy -i "$image" "$tmp/FILL.BIN" ::/
    fi
    rc=0
    timeout 25 "${QEMU_SYSTEM_I386:-qemu-system-i386}" -machine pc,accel=tcg -m 16 -boot a \
        -drive "file=$image,format=raw,if=floppy" -nic none -vga none -display none -serial none \
        -monitor none -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04 || rc=$?
    [ "$rc" -eq 33 ] || { echo "QEMU $mode: unexpected exit $rc" >&2; exit 1; }
    mcopy -i "$image" ::FDCLOG.BIN "$tmp/$mode.log"
done
python3 - "$tmp" <<'PY'
import hashlib, sys
from pathlib import Path
from scripts.check_dma_transfer_log import validate_transfer_log
from scripts.test_check_dma_transfer_log import TransferLogTests

root = Path(sys.argv[1])
expected = (root / "good.input").read_bytes()
digest = hashlib.sha256(expected).hexdigest()
read = lambda mode: (root / f"{mode}.log").read_bytes()
assert validate_transfer_log(read("good"), digest=digest, terminal_exit_code=0, **TransferLogTests.pins) == tuple(range(10))
for mode, lo, hi in [("short", 76, 76), ("oversize", 684, 684),
                     ("full", 456, 512), ("commit", 228, 304)]:
    log = read(mode)
    assert lo <= len(log) <= hi and expected.startswith(log), (mode, len(log))
    try:
        validate_transfer_log(log, digest=digest, terminal_exit_code=0, **TransferLogTests.pins)
    except ValueError:
        continue
    raise SystemExit(f"{mode} incorrectly validated")
print("QEMU FDC1: full readback, replay refusal, and short/oversize/full/commit-failure prefixes PASS.")
print("Commit failure was injected; no physical storage durability or DMA was tested.")
PY
