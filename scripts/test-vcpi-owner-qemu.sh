#!/bin/sh
# Disposable floppy only. No network, PCI probing, DMA or real hardware.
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
fetch https://github.com/Baron-von-Riedesel/Jemm/releases/download/v5.87/JemmB_v587.zip jemm.zip 2584e43d02b5ebfaecd1ecd734a8b79ebef37b7df54e211190aa29e6b469f073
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
nasm -f bin fixtures/ath5k-page-owner/vcpiown.asm -o "$tmp/VCPIOWN.COM"
printf 'bits 16\norg 0x100\nmov dx,0xf4\nmov al,0x10\nout dx,al\n' > "$tmp/exit.asm"
nasm -f bin "$tmp/exit.asm" -o "$tmp/EXITVM.COM"
truncate -s 1474560 "$tmp/base.img"
mkfs.fat -F 12 -n VCPISMOKE "$tmp/base.img" >/dev/null
python3 - "$tmp" <<'PY'
import sys
from pathlib import Path
root = Path(sys.argv[1])
boot = (root / "boot.bin").read_bytes()
assert len(boot) == 512
with (root / "base.img").open("r+b") as f:
    sector = bytearray(f.read(512))
    sector[:3], sector[62:], sector[0x24] = boot[:3], boot[62:], 0
    f.seek(0)
    f.write(sector)
PY
mcopy -i "$tmp/base.img" "$tmp/KERNEL.SYS" "$tmp/COMMAND.COM" "$tmp/JEMMEX.EXE" "$tmp/VCPIOWN.COM" "$tmp/EXITVM.COM" ::/
# Separate two-boot lookup-only smoke. No page owner or MEMRUN is executed.
if [ "${2:-}" = "--ddb-only" ]; then
    [ "$#" -eq 2 ] && [ -f "$1/MEMREH.JLM" ]
    nasm -f bin fixtures/ath5k-recovery/ddbscan.asm -o "$tmp/DDBSCAN.COM"
    printf 'DEVICE=JEMMEX.EXE NOEMS D=64\r\nFILES=20\r\nBUFFERS=10\r\nSHELL=COMMAND.COM /P\r\n' >"$tmp/CONFIG.SYS"
    for mode in absent visible; do
        img="$tmp/ddb-$mode.img"
        cp "$tmp/base.img" "$img"
        mcopy -i "$img" "$tmp/DDBSCAN.COM" "$tmp/CONFIG.SYS" ::/
        if [ "$mode" = visible ]; then
            mcopy -i "$img" "$tmp/JLOAD.EXE" "$1/MEMREH.JLM" ::/
        fi
        {
            printf '@ECHO OFF\r\n'
            if [ "$mode" = visible ]; then
                printf 'JLOAD MEMREH.JLM >LOAD.LOG\r\nIF ERRORLEVEL 1 GOTO FAIL\r\n'
            fi
            printf 'DDBSCAN BAD >BAD.TXT\r\nIF ERRORLEVEL 3 GOTO FAIL\r\nIF NOT ERRORLEVEL 2 GOTO FAIL\r\n'
            printf 'DDBSCAN >DDB.TXT\r\n'
            if [ "$mode" = visible ]; then
                printf 'IF ERRORLEVEL 2 GOTO FAIL\r\nIF NOT ERRORLEVEL 1 GOTO FAIL\r\n'
            else
                printf 'IF ERRORLEVEL 1 GOTO FAIL\r\n'
            fi
            printf 'ECHO PASS>RESULT.TXT\r\nGOTO END\r\n:FAIL\r\nECHO FAIL>RESULT.TXT\r\n:END\r\nEXITVM\r\n'
        } >"$tmp/AUTOEXEC.BAT"
        mcopy -i "$img" "$tmp/AUTOEXEC.BAT" ::/
        rc=0
        timeout 25 "${QEMU_SYSTEM_I386:-qemu-system-i386}" -machine pc,accel=tcg -m 16 -boot a \
            -drive "file=$img,format=raw,if=floppy" -nic none -vga none -display none -serial none \
            -monitor none -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04 || rc=$?
        [ "$rc" -eq 33 ]
        for name in DDB BAD RESULT; do
            mcopy -i "$img" "::${name}.TXT" "$tmp/$mode.$name"
        done
    done
    python3 - "$tmp" <<'PY'
from hashlib import sha256
from pathlib import Path
import sys
from scripts.check_ddbscan import inspect_ddbscan

root = Path(sys.argv[1])
for mode, code, expected in [("absent", 0, ()), ("visible", 1, ("FD0B",))]:
    assert (root / f"{mode}.RESULT").read_bytes().strip() == b"PASS"
    assert not (root / f"{mode}.BAD").read_bytes()
    data = (root / f"{mode}.DDB").read_bytes()
    report = inspect_ddbscan(data, expected_sha256=sha256(data).hexdigest(), exit_code=code)
    assert report["visible"] == expected, report
print("FreeDOS/Jemm VM: no visible endpoints in clean boot; MEMREH FD0B visible after load; argument refused.")
PY
    mkdir -p out
    mkdir out/ddbscan-diagnostic
    cp "$tmp/DDBSCAN.COM" out/ddbscan-diagnostic/
    (cd out/ddbscan-diagnostic; sha256sum DDBSCAN.COM >SHA256SUMS)
    exit 0
fi

boot=184b649e95784a22858b0118e1a32a07
for mode in jemm nojemm; do
    image="$tmp/$mode.img"
    cp "$tmp/base.img" "$image"
    (
        if [ "$mode" = jemm ]; then printf 'DEVICE=JEMMEX.EXE NOEMS D=64\r\n'; fi
        printf 'FILES=20\r\nBUFFERS=10\r\nSHELL=COMMAND.COM /P\r\n'
    ) > "$tmp/CONFIG.SYS"
    {
        printf '@ECHO OFF\r\n'
        printf 'VCPIOWN 00000000000000000000000000000000\r\nIF ERRORLEVEL 3 GOTO FAIL\r\nIF NOT ERRORLEVEL 2 GOTO FAIL\r\nIF EXIST VCPI.RSV GOTO FAIL\r\n'
        printf 'VCPIOWN %s\r\n' "$boot"
        if [ "$mode" = jemm ]; then
            printf 'IF ERRORLEVEL 1 GOTO FAIL\r\n'
        else
            printf 'IF ERRORLEVEL 5 GOTO FAIL\r\nIF NOT ERRORLEVEL 4 GOTO FAIL\r\n'
        fi
        printf 'IF NOT EXIST VCPI.RSV GOTO FAIL\r\nVCPIOWN %s\r\nIF ERRORLEVEL 4 GOTO FAIL\r\nIF NOT ERRORLEVEL 3 GOTO FAIL\r\n' "$boot"
        printf 'ECHO PASS>RESULT.TXT\r\nGOTO END\r\n:FAIL\r\nECHO FAIL>RESULT.TXT\r\n:END\r\nEXITVM\r\n'
    } > "$tmp/AUTOEXEC.BAT"
    mcopy -i "$image" "$tmp/CONFIG.SYS" "$tmp/AUTOEXEC.BAT" ::/
    status=0
    timeout 30 "${QEMU_SYSTEM_I386:-qemu-system-i386}" -machine pc,accel=tcg -m 32 -boot a \
        -drive "file=$image,format=raw,if=floppy" -nic none -vga none -display none -serial none \
        -monitor none -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04 || status=$?
    [ "$status" -eq 33 ] || { echo "QEMU $mode: exit $status" >&2; exit 1; }
    mcopy -i "$image" ::RESULT.TXT "$tmp/$mode.result"
    mcopy -i "$image" ::VCPI.RSV "$tmp/$mode.receipt"
done
python3 - "$tmp" "$boot" <<'PY'
import hashlib, sys
from pathlib import Path
from scripts.check_jemm_fixture_binding import read_boot_owner

root, boot = Path(sys.argv[1]), sys.argv[2]
for mode in ("jemm", "nojemm"):
    assert (root / f"{mode}.result").read_bytes().strip() == b"PASS", mode
receipt = (root / "jemm.receipt").read_bytes()
# Local floppy image is the independent evidence source in this isolated smoke.
owner = read_boot_owner(expected_boot=boot, owner_bytes=receipt,
                        trusted_owner_sha256=hashlib.sha256(receipt).hexdigest())
assert (root / "nojemm.receipt").read_bytes() == b"", "missing VCPI must not produce a receipt"
print(f"QEMU Jemm v5.87: reserved 4096 bytes at {owner['base']:#010x}.")
print("Both boots: malformed nonce and replay refused; missing VCPI emitted no receipt.")
print("Owner stage only: no mapping, bus mastering, DMA or target hardware.")
PY

# Optional memory-only rehearsal. Host must see the fresh owner receipt before
# returning an address, in the SAME boot. No physical configuration is used.
if [ "${1:-}" != "" ]; then
    cp "$tmp/base.img" "$tmp/memory.img"
    mcopy -i "$tmp/memory.img" "$tmp/JLOAD.EXE" "$1/MEMREH.JLM" ::/
    if [ "${2:-}" = --target-package ]; then
        nasm -D TARGET_PACKAGE -f bin fixtures/ath5k-dma-resident/qemu-client.asm -o "$tmp/QMEMREH.COM"
        mcopy -i "$tmp/memory.img" "$1/MEMRUN.COM" ::/
    else
        nasm -f bin fixtures/ath5k-dma-resident/qemu-client.asm -o "$tmp/QMEMREH.COM"
    fi
    printf 'DEVICE=JEMMEX.EXE NOEMS D=64\r\nFILES=20\r\nBUFFERS=10\r\nSHELL=COMMAND.COM /P\r\n' > "$tmp/CONFIG.SYS"
    boot="$(python3 -c 'import secrets; print(secrets.token_hex(16))')"
    {
        printf '@ECHO OFF\r\nVCPIOWN %s\r\nIF ERRORLEVEL 1 GOTO FAIL\r\n' "$boot"
        printf 'JLOAD MEMREH.JLM >LOAD.LOG\r\nIF ERRORLEVEL 1 GOTO FAIL\r\nQMEMREH >RUN.LOG\r\n'
        if [ "${2:-}" = --target-package ]; then
            printf 'IF ERRORLEVEL 1 GOTO FAIL\r\nMEMRUN\r\nIF ERRORLEVEL 1 GOTO FAIL\r\n'
            printf 'MEMRUN\r\nIF ERRORLEVEL 23 GOTO FAIL\r\nIF NOT ERRORLEVEL 22 GOTO FAIL\r\n'
            printf 'JLOAD -u MEMREH.JLM >UNLOAD.LOG\r\nECHO PASS>RESULT.TXT\r\nGOTO END\r\n'
        fi
        printf 'IF ERRORLEVEL 7 GOTO FAIL\r\nIF ERRORLEVEL 6 GOTO BINDFAIL\r\nIF ERRORLEVEL 1 GOTO FAIL\r\nJLOAD -u MEMREH.JLM >UNLOAD.LOG\r\nECHO PASS>RESULT.TXT\r\nGOTO END\r\n'
        printf ':BINDFAIL\r\nECHO BINDFAIL>RESULT.TXT\r\nGOTO END\r\n'
        printf ':FAIL\r\nECHO FAIL>RESULT.TXT\r\n:END\r\nEXITVM\r\n'
    } > "$tmp/AUTOEXEC.BAT"
    mcopy -i "$tmp/memory.img" "$tmp/CONFIG.SYS" "$tmp/AUTOEXEC.BAT" "$tmp/QMEMREH.COM" ::/
    # With stock Jemm, the optional fourth argument to the host checker
    # makes the known failure an explicit regression, not a mapping pass.
    if [ "${2:-}" = --expect-stock-refusal ] || [ "${2:-}" = --target-package ]; then
        set -- "$2"
    elif [ "$#" -eq 1 ]; then
        set --
    else
        echo "Usage: $0 [built-module-directory [--expect-stock-refusal]]" >&2
        exit 2
    fi
    python3 scripts/check_memreh_qemu.py "${QEMU_SYSTEM_I386:-qemu-system-i386}" "$tmp/memory.img" "$boot" "$@"
fi
