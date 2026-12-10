#!/bin/sh
# Separate RAM boot, using the integrated Gate 4a Sound Blaster path.
set -eu
out="$PWD/out/dynabook-game"
mkdir -p "$out"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
sh crates/gate1-svc/build.sh
nasm -DFERRIC_GAME_BOOT=1 -f bin crates/cbprobe/asm/audprobe.asm -o "$tmp/AUDPROBE.COM"
# HDPMI can report a nonzero process status after successful TSR install.
# Probe its advertised 32-bit entry instead of interpreting that exit code.
cat > "$tmp/dpmiok.asm" <<'NASM'
cpu 386
bits 16
org 100h
 mov ax,1687h
 int 2fh
 test ax,ax
 jnz fail
 test bx,1
 jz fail
 mov ax,es
 or ax,di
 jz fail
 mov ax,4c00h
 int 21h
fail:
 mov ax,4c01h
 int 21h
NASM
nasm -f bin "$tmp/dpmiok.asm" -o "$tmp/DPMIOK.COM"
sh scripts/build-game-freedos-floppy.sh "$tmp/game.img"
mcopy -i "$tmp/game.img" "$tmp/DPMIOK.COM" ::/
mcopy -i "$tmp/game.img" out/FERRIC.JLM "$tmp/AUDPROBE.COM" \
  /opt/freedos/jemm/QPIEMU.DLL /opt/freedos/hdpmi/hdpmi32i.exe ::/
python3 - "$tmp" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
files = {
  "CONFIG.SYS": """DEVICE=JEMMEX.EXE NOEMS D=64
FILES=24
BUFFERS=10
LASTDRIVE=Z
SHELL=COMMAND.COM /P
""",
  "AUTOEXEC.BAT": r"""@ECHO OFF
ECHO Integrated Ferric game-audio trial. No audio drivers have been started.
ECHO On the DynaBook SS 2000M only, run A:\GAMEAUD to enable Sound Blaster Pro.
ECHO No game or installation is included.
""",
  "GAMEAUD.BAT": r"""@ECHO OFF
IF EXIST A:\AUDSTART.TAG GOTO REPEAT
ECHO Audio startup attempted > A:\AUDSTART.TAG
IF NOT EXIST A:\AUDSTART.TAG GOTO FAIL
A:\JLOAD.EXE A:\FERRIC.JLM
IF ERRORLEVEL 1 GOTO FAIL
A:\JLOAD.EXE A:\QPIEMU.DLL
IF ERRORLEVEL 1 GOTO FAIL
A:\HDPMI32I.EXE -r
A:\DPMIOK.COM
IF ERRORLEVEL 1 GOTO FAIL
ECHO GAMEAUD: 32-bit DPMI ready.
A:\AUDPROBE.COM /SB
IF ERRORLEVEL 1 GOTO FAIL
SET BLASTER=A220 I5 D1 T4
ECHO GAMEAUD: Sound Blaster Pro requested; confirm the AUDPROBE resident message.
GOTO END
:REPEAT
ECHO GAMEAUD: startup already attempted this boot. Do not retry or force unload.
GOTO END
:FAIL
ECHO GAMEAUD: audio did not start. Do not retry or force unload.
:END
""",
}
for name, body in files.items():
    (p / name).write_bytes(body.replace("\r\n", "\n").replace("\n", "\r\n").encode("ascii"))
PY
mcopy -i "$tmp/game.img" "$tmp/CONFIG.SYS" "$tmp/AUTOEXEC.BAT" "$tmp/GAMEAUD.BAT" ::/
python3 scripts/check-game-audio-boot.py "$tmp/game.img"
cp "$tmp/game.img" "$out/GAMEAUD.IMG"
cp docs/drivers/game-audio-boot.md "$out/README.md"
git rev-parse HEAD > "$out/SOURCE.txt"
(cd "$out" && sha256sum GAMEAUD.IMG README.md SOURCE.txt > SHA256SUMS)
