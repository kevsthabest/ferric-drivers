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
    nasm -f bin "$src/alibank.asm" -o "$out/ALIBANK.COM"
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

# Disposable VM only. Keep the TSR probe out of the shipped executable.
if [ "${FERRIC_VSBHDA_GUARDED_REVIEW:-0}" = 1 ]; then
    sed -i '1i#define FERRIC_PAIR_TSR_TEST 1' src/MAIN.C
    make -s -f Linux.mak -W src/MAIN.C ow/VSBHDA.EXE CC=wcc386 CPP=wpp386 LIB=wlib LINK=wlink ASM="$asm" USEJWL=0
    python3 - "$out/PAIRTSR.EXE" <<'PY'
from pathlib import Path
from struct import unpack_from
import sys
b = bytearray(Path("ow/VSBHDA.EXE").read_bytes())
offset, = unpack_from("<I", b, 0x3c)
assert b[offset:offset+4] == b"PE\0\0" and b"FPAIRTSR" in b
b[offset+1] = ord("X")
Path(sys.argv[1]).write_bytes(b)
PY
fi

# Foreground emulator fixture only. The normal VSBHDA and PAIRTSR were already
# built and sealed above, before any MPU test code entered their workspace.
if [ "${FERRIC_VSBHDA_MPU_REHEARSAL:-0}" = 1 ]; then
    test "${FERRIC_VSBHDA_GUARDED_REVIEW:-0}" = 1
    # The DOS executable loads PCI audio backends from .DRV files.
    # Only the AC97 emulator lane receives this pinned companion; don't
    # reuse the separately built ALi support library or ship it to DOS.
    sed -i 's/@jwlink format dos/@$(LINK) format dos/' LinuxDrv.mak
    # The pinned tree supplies the split DPMI helpers, not DPMIDRV.ASM.
    sed -i 's@$(OUTD)/DPMIDRV.obj @@' LinuxDrv.mak
    python3 - <<'PYICHCLOCK'
from pathlib import Path
p = Path("srcdrv/SC_ICH.C")
s = p.read_bytes().decode("ascii").replace("\r\n","\n")
needle = "static unsigned long ICH_readMIXER("
assert s.count(needle)==1
s = s.replace(needle,"static volatile unsigned long ferric_ich_ioc;\n" + needle)
needle = "#ifdef _DEBUG\n\tunsigned int tmp = ich_codec_read(card,reg);"
assert s.count(needle)==1
s = s.replace(needle, """    if (reg==0xfff1) return ferric_ich_ioc;
    if (reg==0xfff0) {
        unsigned status = ich_read_8(card,card->sr_reg);
        unsigned first = ich_read_8(card,ICH_PO_CIV), left = readpicb(card);
        if ((status & (ICH_PO_SR_DCH | ICH_PO_SR_FIFO)) ||
            !(ich_read_8(card,ICH_PO_CR) & ICH_PO_CR_START) ||
            first >= 32 || first != ich_read_8(card,ICH_PO_CIV) ||
            !left || left > card->period_size || (left & 3)) return 0xffffffffUL;
        return first*card->period_size + card->period_size - left;
    }
""" + needle)
needle = "\tstatus &= ICH_PO_SR_LVBCI | ICH_PO_SR_BCIS | ICH_PO_SR_FIFO;"
assert s.count(needle)==1
s = s.replace(needle, """    if ((status & (ICH_PO_SR_BCIS | ICH_PO_SR_DCH | ICH_PO_SR_FIFO)) == ICH_PO_SR_BCIS &&
        (ich_read_8(card,ICH_PO_CR) & ICH_PO_CR_START)) ++ferric_ich_ioc;
""" + needle)
needle = "ICH_sndcard_info.shortname = card->pci_dev.device_name;"
assert s.count(needle)==1
s = s.replace(needle, 'ICH_sndcard_info.shortname = "ICH-PROGRESS-FIXTURE";')
p.write_bytes(s.replace("\n","\r\n").encode("ascii"))
PYICHCLOCK
    mkdir -p owmpudrv
    # These five tiny-model objects were already assembled as required
    # by the external DOS ABI. Keep the rest of the ICH helper build separate.
    for obj in LIBMAIN32 DPRINTF VIOOUT MALLOC SBRK; do
        cp "owdrv/$obj.obj" "owmpudrv/$obj.obj"
    done
    make -s -f LinuxDrv.mak OUTD=owmpudrv owmpudrv/ICH.DRV CC=wcc386 CPP=wpp386 ASM="$asm -Isrcdrv/startup" LIB=wlib LINK=wlink
    cp owmpudrv/ICH.DRV "$out/"
    mkdir -p src/mpu401
    cp "$src/mpu401/"*.h "$src/mpu401/intelligent.c" "$src/mpu401/guest_bus.c" "$src/mpu401/irqprobe.inc" src/mpu401/
    nasm -f bin -DMPU_STREAM_LIVE=1 "$src/mpu401/streamguest.asm" -o "$out/MPULIVE.COM"
    nasm -f bin "$src/mpu401/streamguest.asm" -o "$out/MPUSTRM.COM"
    nasm -f bin -DMPU_STREAM_QUERY=1 "$src/mpu401/splitguest.asm" -o "$out/STRMCHK.COM"
    nasm -f bin "$src/mpu401/splitguest.asm" -o "$out/MPUSPLIT.COM"
    nasm -f bin "$src/mpu401/ichprogress.asm" -o "$out/MPUPROG.COM"
    nasm -f bin "$src/mpu401/clockguest.asm" -o "$out/MPUCLOCK.COM"
    nasm -f bin "$src/mpu401/irqprobe.asm" -o mpuirq.bin
    nasm -f bin "$src/mpu401/irqguest.asm" -o "$out/MPUGUEST.COM"
    nasm -f bin -I"$src/mpu401/" -DMPU_SB_TEST=1 "$src/mpu401/irqguest.asm" -o "$out/MPUSB.COM"
    nasm -f bin -I"$src/mpu401/" -DMPU_SB_TEST=1 -DMPU_STANDARD_TEST=1 "$src/mpu401/irqguest.asm" -o "$out/MPUSTD.COM"
    nasm -f bin -I"$src/mpu401/" -DMPU_SB_TEST=1 -DMPU_STANDARD_TEST=1 -DMPU_PIC_TEST=1 "$src/mpu401/irqguest.asm" -o "$out/MPUPIC.COM"
    nasm -f bin -I"$src/mpu401/" -DMPU_SB_TEST=1 -DMPU_STANDARD_TEST=1 -DMPU_PIC_TEST=1 -DMPU_PIC_REVERSED=1 "$src/mpu401/irqguest.asm" -o "$out/PICBAD.COM"
    nasm -f bin -I"$src/mpu401/" -DMPU_SB_TEST=1 -DMPU_STANDARD_TEST=1 -DMPU_PIC_TEST=1 -DMPU_MASK_TEST=1 "$src/mpu401/irqguest.asm" -o "$out/MPUMASK.COM"
    nasm -f bin "$src/mpu401/picreceipt.asm" -o "$out/PICCHECK.COM"
    python3 - <<'PYBLOB'
from pathlib import Path
blob = Path("mpuirq.bin").read_bytes()
assert 8 < len(blob) <= 256
Path("src/mpu401/irqblob.h").write_text(
    "static const uint8_t irq_blob[] = {" + ",".join(map(str, blob)) + "};\n")
mpu = Path("src/VMPU.C")
v = mpu.read_bytes().decode("ascii").replace("\r\n","\n")
fence = "static void VMPU_Write("
assert v.count(fence) == 1
v = v.replace(fence, """/* Scratch-VM-only adapter: the timed MPU hook is the only producer.
 * Publish the write index once, after copying the complete event. */
int Ferric_MPUQueueEvent(const uint8_t *bytes, unsigned count)
{
#if SOUNDFONT
    unsigned head = vmpu.widx, i;
    unsigned room = (vmpu.ridx - head - 1U) & (BUFSIZE - 1U);
    if (!count || count > room) return 0;
    for (i=0; i<count; ++i)
        vmpu.buffer[(head+i) & (BUFSIZE-1U)] = bytes[i];
    vmpu.widx = (head+count) & (BUFSIZE-1U);
    return 1;
#else
    (void)bytes;
    (void)count;
    return 0;
#endif
}

""" + fence)
mpu.write_bytes(v.replace("\n","\r\n").encode("ascii"))
pic = Path("src/VIRQ.C")
v = pic.read_bytes().decode("ascii").replace("\r\n","\n")
slot = "static uint8_t VPIC_Acc(uint16_t port, uint8_t val, uint16_t flags)"
assert v.count(slot)==1
v = v.replace(slot, """extern int Ferric_MPU_PICEnabled(void);
extern void Ferric_MPU_PICReady(int);
extern int Ferric_MPU_PicWrite(uint16_t,uint8_t);
extern uint8_t Ferric_MPU_MaskWrite(uint16_t,uint8_t,uint8_t);
extern uint8_t Ferric_MPU_MaskRead(uint16_t,uint8_t);

static uint8_t Ferric_MPU_SlaveCommand(uint16_t port,uint8_t value,uint16_t flags)
{
    if (!(flags & TRAPF_OUT)) return UntrappedIO_IN(port);
    if (!Ferric_MPU_PicWrite(port,value)) UntrappedIO_OUT(port,value);
    return value;
}
static uint8_t VPIC_Acc(uint16_t port, uint8_t val, uint16_t flags);
static const PORT_TRAP_HANDLER Ferric_MPU_Slave[] = { Ferric_MPU_SlaveCommand, VPIC_Acc };
""" + slot)
slot = "    return (flags & TRAPF_OUT) ? (VPIC_Write(port, val), val) : VPIC_Read(port);"
assert v.count(slot)==1
v = v.replace(slot, """    if ((flags & TRAPF_OUT) && port==0x20 && Ferric_MPU_PicWrite(port,val)) return val;
""" + slot)
slot = """    if ( hwirq >= 8 )
        PTRAP_AddRange( 0xA1, 0x0001, SPIC_ph );"""
assert v.count(slot)==1
v = v.replace(slot, """    if (Ferric_MPU_PICEnabled()) {
        /* Keep the existing slave-mask owner at A1 within the same range. */
        Ferric_MPU_PICReady(PTRAP_AddRange(0xA0,hwirq >= 8 ? 0x0003 : 0x0001,Ferric_MPU_Slave));
    } else if ( hwirq >= 8 )
        PTRAP_AddRange( 0xA1, 0x0001, SPIC_ph );""")
slot = "static void VPIC_Write(uint16_t port, uint8_t value)"
assert v.count(slot)==1
v = v.replace(slot, """extern uint8_t Ferric_MPU_MaskWrite(uint16_t,uint8_t,uint8_t);
""" + slot)
slot = "    /* port 0x21/0xA1? */"
assert v.count(slot)==1
v = v.replace(slot, "    uint8_t original = value;\n" + slot)
slot = "    UntrappedIO_OUT(port, value);"
assert v.count(slot)==1
v = v.replace(slot, """    if (port==0x21 || port==0xA1) value = Ferric_MPU_MaskWrite(port,original,value);
""" + slot)
slot = "    if ((flags & TRAPF_OUT) && port==0x20 && Ferric_MPU_PicWrite(port,val)) return val;"
assert v.count(slot)==1
v = v.replace(slot, slot + """
    if (!(flags & TRAPF_OUT) && (port==0x21 || port==0xA1))
        return Ferric_MPU_MaskRead(port,VPIC_Read(port));""")
pic.write_bytes(v.replace("\n","\r\n").encode("ascii"))
snd = Path("src/SNDISR.C")
v = snd.read_bytes().decode("ascii").replace("\r\n","\n")
slot = "static int SNDISR_Interrupt( void )"
assert v.count(slot)==1
v = v.replace(slot, """#if SOUNDFONT
extern volatile unsigned Ferric_SplitState;
extern int Ferric_SplitPermit(void);
extern unsigned Ferric_StreamMode;
extern void Ferric_StreamTick(void);
extern int Ferric_StreamFinish(void);
extern int Ferric_MPUQueueEvent(const uint8_t *, unsigned);
static void Ferric_RenderSplit(void *renderer,short *pcm,unsigned frames)
{
    static unsigned offset, next;
    static const unsigned at[] = {240,480,4320,4560};
    static const uint8_t notes[][3] = {{0x90,72,110},{0x90,84,110},{0x80,72,0},{0x80,84,0}};
    static const uint8_t kill[3] = {0xb0,120,0};
    if (Ferric_StreamMode) {
        if (frames>2048 && Ferric_SplitState==2) Ferric_SplitState = 4;
        if (Ferric_SplitPermit()) {
            while (frames && offset<4320) {
                unsigned take = 240 - offset%240;
                if (take>frames) take=frames;
                tsf_render_short(renderer,pcm,take,1);
                pcm+=2*take;
                frames-=take;
                offset+=take;
                if (!(offset%240)) {
                    Ferric_StreamTick();
                    if (Ferric_SplitState==4) break;
                    VMPU_Process_Messages();
                }
            }
            if (offset==4320 && Ferric_SplitState==2) Ferric_SplitState = Ferric_StreamFinish() ? 3 : 4;
        }
        if ((Ferric_SplitState==3 || Ferric_SplitState==4) && !next) {
            if (Ferric_MPUQueueEvent(kill,3)) VMPU_Process_Messages();
            next=4;
        }
        if (frames) tsf_render_short(renderer,pcm,frames,1);
        return;
    }
    if (!Ferric_SplitPermit()) {
        if (Ferric_SplitState==4 && next && next<4) {
            if (Ferric_MPUQueueEvent(kill,3)) VMPU_Process_Messages();
            next=4;
        }
        tsf_render_short(renderer,pcm,frames,1);
        return;
    }
    while (frames && next<4) {
        unsigned take = at[next]-offset;
        if (take>frames) take=frames;
        if (take) tsf_render_short(renderer,pcm,take,1);
        pcm+=2*take;
        frames-=take;
        offset+=take;
        if (offset==at[next]) {
            if (!Ferric_MPUQueueEvent(notes[next],3)) {
                Ferric_SplitState=4;
                if (Ferric_MPUQueueEvent(kill,3)) VMPU_Process_Messages();
                break;
            }
            VMPU_Process_Messages();
            if (++next==4) Ferric_SplitState=3;
        }
    }
    if (frames) tsf_render_short(renderer,pcm,frames,1);
}
#endif

""" + slot)
slot = "        tsf_render_short(tsfrenderer, isr.pPCM, nSamples, 1);"
assert v.count(slot)==1
v = v.replace(slot,"        Ferric_RenderSplit(tsfrenderer,isr.pPCM,nSamples);")
snd.write_bytes(v.replace("\n","\r\n").encode("ascii"))
au = Path("src/AU_CARDS.C")
v = au.read_bytes().decode("ascii").replace("\r\n","\n")
v += """
/* Scratch probe only. MAIN's normal audio handle remains opaque. */
int Ferric_ICH_Check(void *handle)
{
    struct audioout_info_s *aui = handle;
    return aui && aui->card_handler && aui->card_handler->card_readmixer &&
        !strcmp(aui->card_handler->shortname,"ICH-PROGRESS-FIXTURE") &&
        aui->freq_card==48000 && aui->card_period_size==2048 &&
        aui->card_dmasize==4096 && aui->card_bytespersign==4;
}
uint32_t Ferric_ICH_Read(void *handle,unsigned index)
{
    struct audioout_info_s *aui = handle;
    if (!Ferric_ICH_Check(handle) || (index!=0xfff0 && index!=0xfff1)) return 0xffffffffUL;
    return aui->card_handler->card_readmixer(aui,index);
}
"""
au.write_bytes(v.replace("\n","\r\n").encode("ascii"))
main = Path("src/MAIN.C")
s = main.read_bytes().decode("ascii").replace("\r\n", "\n")
slot = "    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;"
assert s.count(slot) == 1
s = s.replace(slot, """    if (argc == 2 && (!strcmp(argv[1], "/FMPURESID") || !strcmp(argv[1], "/FMPUCLOCK"))) {
        bOMode = OM_DOS;
        probe_standard = probe_clock = !strcmp(argv[1], "/FMPUCLOCK");
        if (ferric_mpu_rehearse(3))
            return 1;
        goto ferric_pair_tsr;
    }
    if (argc == 2 && (!strcmp(argv[1], "/FMPUPM") || !strcmp(argv[1], "/FMPURM") || !strcmp(argv[1], "/FMPUASYNC"))) {
        bOMode = OM_DOS;
        return ferric_mpu_rehearse(!strcmp(argv[1], "/FMPUASYNC") ? 2 : !strcmp(argv[1], "/FMPURM"));
    }
    if (argc > 1 && (!strcmp(argv[1], "/FMPUSB") || !strcmp(argv[1], "/FMPUMUSIC") || !strcmp(argv[1], "/FMPUSTD") || !strcmp(argv[1], "/FMPUPIC") || !strcmp(argv[1], "/FMPUMASK") || !strcmp(argv[1], "/FMPUPERIOD") || !strcmp(argv[1], "/FMPUSPLIT") || !strcmp(argv[1], "/FMPUSTREAM") || !strcmp(argv[1], "/FMPUSTREAMBP") || !strcmp(argv[1], "/FMPUCONT"))) {
        probe_stream_live = !strcmp(argv[1], "/FMPUCONT");
        Ferric_StreamMode = probe_stream_live || !strcmp(argv[1], "/FMPUSTREAM") || !strcmp(argv[1], "/FMPUSTREAMBP");
        probe_stream_refuse = !strcmp(argv[1], "/FMPUSTREAMBP");
        probe_split = Ferric_StreamMode || !strcmp(argv[1], "/FMPUSPLIT");
        probe_period = probe_split || !strcmp(argv[1], "/FMPUPERIOD");
        probe_music = probe_period || !strcmp(argv[1], "/FMPUMUSIC");
        probe_masks = !strcmp(argv[1], "/FMPUMASK");
        probe_pic = probe_masks || !strcmp(argv[1], "/FMPUPIC");
        probe_standard = probe_pic || !strcmp(argv[1], "/FMPUSTD");
        probe_coex = 1;
        memmove(&argv[1], &argv[2], (argc-1)*sizeof(*argv));
        --argc;
    } else {
        printf("MPUIRQ: test commands only\\n");
        return 1;
    }
""" + slot)
install = "    if (( PTRAP_Install_PortTraps( gvars.rm, gvars.pm ) ) == 0 ) {"
assert s.count(install) == 1
s = s.replace(install, """    if (probe_coex && (!gvars.rm || gvars.mpu || gvars.base!=0x220 ||
                       gvars.irq!=5 || gvars.dma!=1 || gvars.type!=6 ||
                       !probe_coex_prepare())) {
        printf("MPUSB: shared-port setup refused\\n");
        goto errexit;
    }
""" + install)
start = "        if (bOMode & OM_DOS ) bOMode = OM_DIRECT;"
assert s.count(start) == 1
s = s.replace(start, """        if (probe_coex) {
            if (probe_period && !probe_ich_attach(gm.hAU)) goto errexit;
            if (!probe_coex_start()) goto errexit;
            printf("MPUSB: shared SB16/MPU fixture armed\\n");
        }
""" + start)
failure = "errexit:\n"
assert s.count(failure) == 1
s = s.replace(failure,failure + "    if (probe_coex) probe_coex_restore();\n")

release = "        __dpmi_free_dos_memory( rmstksel ); /* free _linear_rmstack */"
assert s.count(release) == 1
s = s.replace(release,"        if (!probe_resident)\n" + release)
slot = "uint8_t bOMode;"
assert s.count(slot) == 1
s = s.replace(slot, '#include "mpu401/irqprobe.inc"\n' + slot)
main.write_bytes(s.replace("\n","\r\n").encode("ascii"))
PYBLOB
    make -s -f Linux.mak -W src/MAIN.C ow/VSBHDA.EXE CC=wcc386 CPP=wpp386 LIB=wlib LINK=wlink ASM="$asm" USEJWL=0
    python3 - "$out/MPUIRQ.EXE" <<'PYPX'
from pathlib import Path
from struct import unpack_from
import sys
b = bytearray(Path("ow/VSBHDA.EXE").read_bytes())
offset, = unpack_from("<I", b, 0x3c)
assert b[offset:offset+4] == b"PE\0\0" and b"FMPURM" in b
assert b"FMPURM" not in (Path(sys.argv[1]).parent / "VSBHDA.EXE").read_bytes()
b[offset+1] = ord("X")
Path(sys.argv[1]).write_bytes(b)
PYPX
fi
