#!/bin/sh
# Run in the Ferric build container with pinned source trees mounted read-only.
set -eu
src=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R /jwasm "$work/jwasm"
make -s -C "$work/jwasm" -f GccUnix.mak -j4
asm=$(find "$work/jwasm" -type f -name jwasm | head -1)
cp -R /vsbhda "$work/vsb"
cd "$work/vsb"
if [ "${FERRIC_VSBHDA_GUARDED_REVIEW:-0}" = 1 ]; then
    python3 "$src/patch_guarded_loader.py" "$work/vsb"
fi
export WATCOM=/opt/watcom
export PATH="$WATCOM/binl64:$PATH"
mkdir -p owdrv ow
# The DOS startup objects use 32-bit tiny model and share the module's DS.
for obj in LIBMAIN32 DPRINTF VIOOUT MALLOC SBRK; do
    "$asm" -q -zcw '-D?MODEL=tiny' -Isrcdrv/startup -Foowdrv/$obj.obj srcdrv/startup/$obj.ASM
done
for obj in DPMI30X DPMI507 DPMI80X; do
    "$asm" -q -Foowdrv/$obj.obj srcdrv/$obj.ASM
done
for obj in PHYSMEM DMABUFF PCIBIOS AC97MIX; do
    make -s -f LinuxDrv.mak CC=wcc386 owdrv/$obj.obj
done
wcc386 -q -oxa -ms -ecc -5s -fp5 -fpi87 -wcd=111 -Isrcdrv -Iinclude -I"$WATCOM/h" -fo=ali.obj "$src/ALI5451.C"
wlib -q -b -n helpers.lib owdrv/*.obj
wlink format dos file ali.obj,owdrv/LIBMAIN32.obj name ALI5451.DRV \
    alias __sndcard_info=_ALI5451_sndcard_info lib helpers.lib,"$WATCOM/lib386/dos/clib3s.lib" op q,nodefaultlibs disable 1014
# The alternative diagnoses the standalone V86 ABI, never selects audio.
# Opt-in only: no change to the default ALI5451.DRV build or installation.
if [ "${FERRIC_VSBHDA_PREVIEW:-0}" = 1 ]; then
    wcc386 -q -oxa -ms -ecc -5s -fp5 -fpi87 -wcd=111 -Isrcdrv -Iinclude -I"$WATCOM/h" \
        -fo=aliprev.obj "$src/ALIPREV.C"
    wlink format dos file aliprev.obj,owdrv/LIBMAIN32.obj name ALIPREV.DRV \
        alias __sndcard_info=_ALIPREV_sndcard_info lib helpers.lib,"$WATCOM/lib386/dos/clib3s.lib" op q,nodefaultlibs disable 1014
fi
if [ "${FERRIC_VSBHDA_MODEL:-0}" = 1 ]; then
    wcc386 -q -oxa -ms -ecc -5s -fp5 -fpi87 -wcd=111 -Isrcdrv -Iinclude -I"$WATCOM/h" \
        -I"$src" -fo=alimodel.obj "$src/ALIMODEL.C"
    wlink format dos file alimodel.obj,owdrv/LIBMAIN32.obj name ALIMODEL.DRV \
        alias __sndcard_info=_ALIMODEL_sndcard_info lib helpers.lib,"$WATCOM/lib386/dos/clib3s.lib" op q,nodefaultlibs disable 1014
fi
if [ "${FERRIC_VSBHDA_STANDALONE:-0}" = 1 ]; then
    # Link the read-only admission probe into the review driver. Its
    # detect path still cannot select a card or begin native playback.
    wcc386 -q -oxa -ms -ecc -5s -fp5 -fpi87 -wcd=111 -I"$WATCOM/h" \
        -I"$src" -fo=ali_voice0.obj "$src/ali_voice0.c"
    wcc386 -q -oxa -ms -ecc -5s -fp5 -fpi87 -wcd=111 -I"$WATCOM/h" \
        -I"$src" -fo=ali_voice0_pm.obj "$src/ali_voice0_pm.c"
    wcc386 -q -oxa -ms -ecc -5s -fp5 -fpi87 -wcd=111 -Isrcdrv -Iinclude -I"$WATCOM/h" \
        -I"$src" -fo=alistand.obj "$src/ALISTAND.C"
    wlink format dos file alistand.obj,ali_voice0.obj,owdrv/LIBMAIN32.obj name ALISTAND.DRV \
        alias __sndcard_info=_ALISTAND_sndcard_info lib helpers.lib,"$WATCOM/lib386/dos/clib3s.lib" op q,nodefaultlibs disable 1014
fi
# Upstream uses a lowercase stub path in Linux.mak.
ln -sf RES res
make -s -f Linux.mak ow/VSBHDA.EXE CC=wcc386 CPP=wpp386 LIB=wlib LINK=wlink ASM="$asm" USEJWL=0
nasm -f bin "$src/prep.asm" -o VSBPREP.COM
if [ "${FERRIC_VSBHDA_GUARDED_REVIEW:-0}" = 1 ]; then
    nasm -f bin "$src/alitrace.asm" -o "$out/ALITRACE.COM"
fi
# Match upstream's PATCHPE step for WLink. FreeDOS uses the HX DOS stub
# for PX files; an ordinary PE signature gives DOS loader error 11.
python3 - <<'PYBUILD'
from pathlib import Path
from struct import unpack_from
p = Path("ow/VSBHDA.EXE")
b = bytearray(p.read_bytes())
offset, = unpack_from("<I", b, 0x3c)
assert b[offset:offset+4] == b"PE\0\0"
b[offset+1] = ord("X")
p.write_bytes(b)
for name in ("ALI5451.DRV", "ALIPREV.DRV", "ALIMODEL.DRV", "ALISTAND.DRV"):
    path = Path(name)
    if name != "ALI5451.DRV" and not path.exists():
        continue
    drv = path.read_bytes()
    assert drv[:2] == b"MZ" and unpack_from("<H", drv, 6)[0] == 0, name
PYBUILD
# Build the matching JLM in isolation from the default image outputs.
mkdir "$work/ferric"
(cd "$src/../.." && tar -cf - .cargo Cargo.toml Cargo.lock crates scripts targets rust-toolchain.toml) | tar -xf - -C "$work/ferric"
(cd "$work/ferric" && sh crates/gate1-svc/build.sh)
cp ow/VSBHDA.EXE ALI5451.DRV VSBPREP.COM "$work/ferric/out/FERRIC.JLM" /opt/freedos/jemm/QPIEMU.DLL "$out/"

if [ "${FERRIC_VSBHDA_PREVIEW:-0}" = 1 ]; then
    cp ALIPREV.DRV "$out/"
fi

if [ "${FERRIC_VSBHDA_MODEL:-0}" = 1 ]; then
    cp ALIMODEL.DRV "$out/"
fi
if [ "${FERRIC_VSBHDA_STANDALONE:-0}" = 1 ]; then
    cp ALISTAND.DRV "$out/"
fi
# This executable is for a disposable emulator, never for native packaging.
if [ "${FERRIC_VSBHDA_GUS_REHEARSAL:-0}" = 1 ]; then
    sed -i '/^$(OUTD)\/ICH.DRV:/,+1 s/@jwlink /@$(LINK) /' LinuxDrv.mak
    sed -i 's/$(OUTD)\/DPMIDRV.obj[[:space:]]*//' LinuxDrv.mak
    mkdir -p owgusdrv
    for obj in LIBMAIN32 DPRINTF VIOOUT MALLOC SBRK; do
        "$asm" -q -zcw '-D?MODEL=tiny' -Isrcdrv/startup -Foowgusdrv/$obj.obj srcdrv/startup/$obj.ASM
    done
    # Separate unmodified ICH backend for the normal hardware IRQ path.
    make -s -f LinuxDrv.mak OUTD=owgusdrv owgusdrv/ICH.DRV CC=wcc386 CPP=wpp386 ASM="$asm" LIB=wlib LINK=wlink
    cp owgusdrv/ICH.DRV "$out/ICHIRQ.DRV"
    rm owgusdrv/SC_ICH.obj owgusdrv/ICH.DRV
    # Foreground capture polls the ring and owns no physical IRQ handler.
    # Do not request ICH period interrupts in this disposable driver only.
    sed -i 's/ICH_PO_CR_START | ICH_PO_CR_IOCE \/\* | ICH_PO_CR_LVBIE \*\//ICH_PO_CR_START/' srcdrv/SC_ICH.C
    grep -F 'ich_write_8( card, ICH_PO_CR, ICH_PO_CR_START );' srcdrv/SC_ICH.C
    make -s -f LinuxDrv.mak OUTD=owgusdrv owgusdrv/ICH.DRV CC=wcc386 CPP=wpp386 ASM="$asm" LIB=wlib LINK=wlink
    cp owgusdrv/ICH.DRV "$out/"
    mkdir -p src/gf1
    cp "$src/gf1/"*.h "$src/gf1/gf1.c" "$src/gf1/sample_engine.c" "$src/gf1/register_engine.c" "$src/gf1/dma3.c" "$src/gf1/probe.inc" src/gf1/
    nasm -f bin "$src/gf1/probe.asm" -o gusprobe.bin
    nasm -f bin "$src/gf1/guest.asm" -o "$out/GUSGUEST.COM"
    nasm -f bin -I"$src/gf1/" "$src/gf1/sb-coex.asm" -o "$out/GUSSB.COM"
    nasm -f bin "$src/gf1/pio-status.asm" -o "$out/GUSSTAT.COM"
    python3 "$src/gf1/shared-vdma/adapt.py" src/VDMA.C vdma-candidate.c
    mv vdma-candidate.c src/VDMA.C
    python3 "$src/gf1/patch-probe.py"
    make -s -f Linux.mak -W src/MAIN.C -W src/PTRAP.C -W src/SNDISR.C -W src/AU_CARDS.C -W src/VDMA.C -W src/VIRQ.C ow/VSBHDA.EXE CC=wcc386 CPP=wpp386 LIB=wlib LINK=wlink ASM="$asm" USEJWL=0
    python3 - "$out/GUSPROBE.EXE" <<'PYGUS'
from pathlib import Path
from struct import unpack_from
import sys
b = bytearray(Path("ow/VSBHDA.EXE").read_bytes())
off, = unpack_from("<I", b, 0x3c)
assert b[off:off+4] == b"PE\0\0" and b"FGUSRM" in b
assert b"FGUSRM" not in (Path(sys.argv[1]).parent / "VSBHDA.EXE").read_bytes()
b[off+1] = ord("X")
Path(sys.argv[1]).write_bytes(b)
PYGUS
    if [ "${FERRIC_VSBHDA_GUARDED_REVIEW:-0}" = 1 ]; then
        python3 -c 'from pathlib import Path; p=Path("src/MAIN.C"); b=p.read_bytes(); old=b"#define GUS_NATIVE_LAUNCHER 0"; assert b.count(old)==1; p.write_bytes(b.replace(old,b"#define GUS_NATIVE_LAUNCHER 1"))'
        grep -F '#define GUS_NATIVE_LAUNCHER 1' src/MAIN.C
        make -s -f Linux.mak -W src/MAIN.C ow/VSBHDA.EXE CC=wcc386 CPP=wpp386 LIB=wlib LINK=wlink ASM="$asm" USEJWL=0
        python3 - "$out/GUSALI.EXE" <<'PYGUSALI'
from pathlib import Path
from struct import unpack_from
import sys
p = Path(sys.argv[1])
b = bytearray(Path("ow/VSBHDA.EXE").read_bytes())
off, = unpack_from("<I", b, 0x3c)
assert b[off:off+4] == b"PE\0\0" and b"/FGUSALI" in b
assert b"/FGUSALI" not in (p.parent / "VSBHDA.EXE").read_bytes()
assert b"/FGUSALI" not in (p.parent / "GUSPROBE.EXE").read_bytes()
b[off+1] = ord("X")
p.write_bytes(b)
PYGUSALI
        if [ "${FERRIC_VSBHDA_GUS_DMA_DOS:-0}" = 1 ]; then
            cp "$src/gf1/transfer-model/transfer.h" src/gf1/gf1_transfer.h
            cp "$src/gf1/transfer-model/dma-dos.inc" src/gf1/
            cp "$src/../../out/gf1-wide-pinned/register_engine.c" "$src/../../out/gf1-wide-pinned/register_engine.h" src/gf1/
            nasm -f bin "$src/gf1/transfer-model/tick-dos.asm" -o gf1-xfer-tick.bin
            python3 "$src/gf1/transfer-model/patch-dma-dos.py"
            make -s -f Linux.mak -W src/MAIN.C -W src/VDMA.C ow/VSBHDA.EXE CC=wcc386 CPP=wpp386 LIB=wlib LINK=wlink ASM="$asm" USEJWL=0
            python3 - "$out/GUSXFER.EXE" <<'PYGUSDMA'
from pathlib import Path
from struct import unpack_from
import sys
p = Path(sys.argv[1])
b = bytearray(Path("ow/VSBHDA.EXE").read_bytes())
off, = unpack_from("<I", b, 0x3c)
assert b[off:off+4] == b"PE\0\0" and b"/FGUSXFER" in b and b"/FGUSALI" not in b
for released in ("GUSALI.EXE", "GUSPROBE.EXE", "VSBHDA.EXE"):
    assert all(mode not in (p.parent/released).read_bytes() for mode in (b"/FGUSXFER", b"/FGUSAUTO", b"/FGUSNP", b"/FGUSIRQ7"))
b[off+1] = ord("X")
p.write_bytes(b)
PYGUSDMA
        fi
    fi
fi
