#!/usr/bin/env python3
"""Wire the fallible lifecycle into the pinned VSBHDA review build only."""
import hashlib
import shutil
import sys
from pathlib import Path

VSBHDA_AU_SHA = "12692d0481f8e3028a940ce0122be80fbf3f86c0b3f827900493b1e2f466faca"
VSBHDA_MAIN_SHA = "7546e865d809e3d8c27c771537dc2d65bf18c9956df30af0e20a3554e6f7ffa7"


def once(text, old, new):
    if text.count(old) != 1:
        raise SystemExit(f"unexpected VSBHDA loader source at {old.splitlines()[0]}")
    return text.replace(old, new, 1)


VSBHDA_SNDISR_SHA = "90966c2c012a3b14cb995db19476cfbee7943577d9539f2be5c38d43e8154aa4"
VSBHDA_VMPU_SHA = "5050ff0df9428e9c6615ac1a2aec7042769fb85efc83c14f24b760646100998d"
VSBHDA_PTRAP_SHA = "073aa852d449e797cb3e0d30c61a2534b5b3022e08f14b73b31a3aff0257c7af"
VSBHDA_STACKISR_SHA = "b43b5af9768b50dbb848c49315c18d88abbb39ad1493186feeac88e2ac2b492b"
VSBHDA_CONFIG_H_SHA = "31479054f6635090859a25e3e1353485103a6b39933d47c390ea33b352fd7c76"
VSBHDA_CONFIG_INC_SHA = "edbbf78263469ad87ca18edec11245137235a9b24a88f0299e51d679e17011e1"
VSBHDA_VIRQ_SHA = "b5b420b5ee6c2c3eba99c594612eaabe51cfdc3ba966f29ec42320ed0eb6c35a"
VSBHDA_RMCODE1_SHA = "c866a67f12e48810a14b266c6b1a3bc78b5683d9e2eb924f7800843d24d5d6af"


def patch_config(root):
    for rel, sha, old, new in [
        ("src/CONFIG.H", VSBHDA_CONFIG_H_SHA, "#define SETIF     1", "#define SETIF     0"),
        ("src/CONFIG.INC", VSBHDA_CONFIG_INC_SHA, "SETIF     equ 1", "SETIF     equ 0"),
    ]:
        path = root / rel
        raw = path.read_bytes()
        if hashlib.sha256(raw).hexdigest() != sha:
            raise SystemExit(f"VSBHDA {rel} is not the pinned preimage")
        source = raw.decode("ascii")
        crlf = "\r\n" in source
        source = source.replace("\r\n", "\n")
        source = once(source, old, new)
        if crlf:
            source = source.replace("\n", "\r\n")
        path.write_bytes(source.encode("ascii"))


def patch_virq(path):
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_VIRQ_SHA:
        raise SystemExit("VSBHDA VIRQ.C is not the pinned preimage")
    source = raw.decode("ascii")
    crlf = "\r\n" in source
    source = source.replace("\r\n", "\n")
    source = once(source, "case 0xA1: rc = vpic.Mask[1]; break;",
                  "case 0xA1: rc = UntrappedIO_IN(port); break;")
    if crlf:
        source = source.replace("\n", "\r\n")
    path.write_bytes(source.encode("ascii"))


def patch_rmcode1(path):
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_RMCODE1_SHA:
        raise SystemExit("VSBHDA RMCODE1.ASM is not the pinned preimage")
    source = raw.decode("ascii")
    crlf = "\r\n" in source
    source = source.replace("\r\n", "\n")
    source = once(source, '''ife RMPICTRAPDYN
\tcmp dx, [vars.wPICp]
\tje is20
endif''', '''ife RMPICTRAPDYN
\tcmp dx, [vars.wPICp]
\tje is20
\tcmp dx, 0A1h
\tjne @F
\ttest cl, 4
\tjz is20
@@:
endif''')
    if crlf:
        source = source.replace("\n", "\r\n")
    path.write_bytes(source.encode("ascii"))


def patch_ptrap(path):
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_PTRAP_SHA:
        raise SystemExit("VSBHDA PTRAP.C is not the pinned preimage")
    source = raw.decode("ascii")
    crlf = "\r\n" in source
    source = source.replace("\r\n", "\n")
    source = once(source, "extern struct globalvars gvars;\n",
                  "extern struct globalvars gvars;\nextern int ferric_no_cli_handler;\n")
    source = once(source, "_hdpmi_set_cli_handler( _hdpmi_CliHandler );",
                  "if ( !ferric_no_cli_handler ) _hdpmi_set_cli_handler( _hdpmi_CliHandler );")
    source = once(source, "_hdpmi_set_cli_handler( NULL );",
                  "if ( !ferric_no_cli_handler ) _hdpmi_set_cli_handler( NULL );")
    if crlf:
        source = source.replace("\n", "\r\n")
    path.write_bytes(source.encode("ascii"))


def patch_stackisr(path):
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_STACKISR_SHA:
        raise SystemExit("VSBHDA STACKISR.ASM is not the pinned preimage")
    source = raw.decode("ascii")
    crlf = "\r\n" in source
    source = source.replace("\r\n", "\n")
    source = once(source, '''if not SETIF
;--- v1.6: if SETIF is 1, then interrupts were enabled inside the sound ISR;
;---       else they must be reenabled now.
\tpush eax
\tinsPUSHF
\tmov ax,901h
\tcall cs:[oldint31]
\tpop eax
endif''', '''\t;--- Interrupts were disabled before PIC_SendEOI so a shared level-triggered
\t;--- IRQ cannot re-enter before __djgpp_stack_top unwinds; re-enable now.
\tpush eax
\tinsPUSHF
\tmov ax,901h
\tcall cs:[oldint31]
\tpop eax''')
    if crlf:
        source = source.replace("\n", "\r\n")
    path.write_bytes(source.encode("ascii"))


def patch_vmpu(path):
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_VMPU_SHA:
        raise SystemExit("VSBHDA VMPU.C is not the pinned preimage")
    source = raw.decode("ascii")
    crlf = "\r\n" in source
    source = source.replace("\r\n", "\n")
    source = once(source, "    unsigned int widx;", "    volatile unsigned int widx;")
    source = once(source, "    unsigned int ridx;", "    volatile unsigned int ridx;")
    source = once(source, "    unsigned char buffer[BUFSIZE];", "    volatile unsigned char buffer[BUFSIZE];")
    start = source.index("\t\tvmpu.buffer[vmpu.widx++] = value;")
    end = source.index("# endif\n", start) + len("# endif\n")
    source = once(source, source[start:end], '''        unsigned int write = vmpu.widx;
        unsigned int next = (write + 1) & (BUFSIZE - 1);
        /* Reserve one slot so full never aliases empty. Publish only
         * after the byte is stored; a full queue retains older data. */
        if (next != vmpu.ridx) {
            vmpu.buffer[write] = value;
            vmpu.widx = next;
        }
''')
    source = once(source, "(( vmpu.widx - vmpu.ridx ) == -1 ? 0x40 : 0)",
                  "((((vmpu.widx + 1) & (BUFSIZE - 1)) == vmpu.ridx) ? 0x40 : 0)")
    source = once(source, "    for ( ;vmpu.ridx != vmpu.widx;", '''    /* Leave bytes posted during this invocation for the next IRQ. */
    const unsigned int end = vmpu.widx;
    for ( ;vmpu.ridx != end;''')
    source = once(source, "vmpu.ridx++, vmpu.ridx &= BUFSIZE-1",
                  "vmpu.ridx = (vmpu.ridx + 1) & (BUFSIZE - 1)")
    source = once(source, "        tsf_set_max_voices(tsfrenderer, gvars.voices);", '''        if (!tsf_set_max_voices(tsfrenderer, gvars.voices)) {
            printf("TSF: voice allocation failed\\n");
            tsf_close(tsfrenderer);
            tsfrenderer = NULL;
            return;
        }''')
    source = once(source, "static const PORT_TRAP_HANDLER MPU_ph[] = {", '''/* Consumer runs inside the native sound IRQ before nesting is enabled. */
void VMPU_DrainHardware(void (*sink)(void *, unsigned), void *ctx)
{
    const unsigned end = vmpu.widx;
    unsigned i;
    for (i = 0; i < 48 && vmpu.ridx != end; ++i) {
        unsigned byte = vmpu.buffer[vmpu.ridx];
        vmpu.ridx = (vmpu.ridx + 1) & (BUFSIZE - 1);
        sink(ctx, byte);
    }
}

void VMPU_DiscardHardware(void)
{
    vmpu.ridx = vmpu.widx;
}

static const PORT_TRAP_HANDLER MPU_ph[] = {''')
    if crlf:
        source = source.replace("\n", "\r\n")
    path.write_bytes(source.encode("ascii"))


def main(root):
    main_file = root / "src" / "MAIN.C"
    raw = main_file.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_MAIN_SHA:
        raise SystemExit("VSBHDA MAIN.C is not the pinned preimage")
    text = raw.decode("ascii").replace("\r\n", "\n")
    text = once(text, '#include "AU_CARDS.H"\n', '''#include "AU_CARDS.H"
#include "ferric_loader_test.h"
#include "ferric_xms_probe.h"
#include "ali_midi_bank.h"
#include "ali_sf_bank.h"
#include <time.h>

#if !VMPU || !SOUNDFONT
#error Ferric guarded VSBHDA requires VMPU and TinySoundFont
#endif
#include "tsf/TSF.H"
extern tsf *tsfrenderer;
extern struct globalvars gvars;
int ferric_native_requested;
int ferric_native_trace_requested;
int ferric_no_cli_handler;
static int ferric_native_note_requested, ferric_native_midi_requested;
static const char *ferric_bank_path, *ferric_sf_path, *ferric_alt_path;
static int ferric_live_requested;
static uint32_t ferric_bank_limit = ASB_DEFAULT_BYTES;
static const uint8_t *ferric_bank_data, *ferric_alt_data;
static unsigned ferric_bank_bytes, ferric_alt_bytes;
extern int ferric_native_selected(void *);
extern int ferric_native_buffer(void *, uint32_t, void *, unsigned, unsigned);
extern int ferric_native_arm(void *);
extern int ferric_native_note_probe(void *, uint32_t);
extern int ferric_native_midi_setup(void *, uint32_t);
extern int ferric_native_sf_setup(void *, uint32_t, const void *, unsigned);
extern int ferric_native_sf_second(void *, uint32_t, const void *, unsigned);
extern int ferric_native_sf_live(void *, uint32_t, const void *, unsigned,
                                 const void *, unsigned, uint32_t);
extern int ferric_sf_compile(struct tsf_stream *, uint8_t *(*)(uint32_t), unsigned *);
extern int ferric_native_playing(void *);
extern void ferric_native_kick_capture(void *);
extern void ferric_native_kick_report(void);

/* The diagnostic uses VMPU's actual file loader and MIDI byte path, and no
 * chosen card or PCM hardware. MPU is not registered in this probe. */
static int ferric_soundfont_probe(char *path)
{
    short pcm[512];
    unsigned i;
    int rc = 1;
    gvars.soundfont = path;
    gvars.mpu = 0;
    VMPU_Init(22050);
    if (tsfrenderer && tsf_get_presetcount(tsfrenderer) > 0) {
        VMPU_SBMidi_RawWrite(0xc0);
        VMPU_SBMidi_RawWrite(0);
        VMPU_SBMidi_RawWrite(0x90);
        VMPU_SBMidi_RawWrite(60);
        VMPU_SBMidi_RawWrite(100);
        VMPU_Process_Messages();
        tsf_render_short(tsfrenderer, pcm, 256, 0);
        rc = 2;
        for (i = 0; i < 512; ++i) {
            if (pcm[i]) {
                rc = 0;
                break;
            }
        }
    }
    VMPU_Exit();
    return rc;
}

/* Foreground only: no selected card, real MPU ports, DMA, or VSBHDA ISR.
 * clock() times batches in DOS; neither a single-period deadline nor an
 * interrupt latency can be concluded from these coarse measurements. */
static int ferric_mix_bench(char *path, unsigned voices)
{
    static short pcm[1024]; /* 512 stereo frames, one native ALi period */
    unsigned group, block, i, peak, lowest, active, audible = 0;
    clock_t start, now, work = 0, largest = 0, span;
    int rc = 1;
    gvars.soundfont = path;
    gvars.mpu = 0;
    gvars.voices = voices;
    VMPU_Init(48000);
    if (!tsfrenderer || !tsf_get_presetcount(tsfrenderer))
        goto done;
    for (i = 0; i < voices; ++i) {
        VMPU_SBMidi_RawWrite(0x90 | (i & 7));
        VMPU_SBMidi_RawWrite(48 + i / 8);
        VMPU_SBMidi_RawWrite(100);
    }
    VMPU_Process_Messages();
    peak = lowest = (unsigned)tsf_active_voice_count(tsfrenderer);
    printf("ALIMIXBENCH: cap=%u start_voices=%u\\n", voices, peak);
    fflush(stdout);
    if (!peak) {
        rc = 2;
        goto done;
    }
    for (group = 0; group < 8; ++group) {
        start = clock();
        for (block = 0; block < 16; ++block) {
            tsf_render_short(tsfrenderer, pcm, 512, 0);
            active = (unsigned)tsf_active_voice_count(tsfrenderer);
            if (active < lowest)
                lowest = active;
            for (i = 0; i < 1024; ++i) {
                if (pcm[i]) {
                    ++audible;
                    break;
                }
            }
        }
        now = clock();
        if (start == (clock_t)-1 || now == (clock_t)-1 || now < start) {
            rc = 3;
            goto done;
        }
        span = now - start;
        work += span;
        if (span > largest)
            largest = span;
    }
    printf("ALIMIXBENCH: cap=%u peak=%u min=%u pcm_blocks=%u "
           "frames=65536 rate=48000\\n", voices, peak, lowest, audible);
    /* The DOS build's formatter consumes two words for %lu. The benchmark's tick counters
     * fit the 32-bit DOS target's unsigned int. */
    printf("ALIMIXTIME: ticks=%u max16_ticks=%u tick_hz=%u\\n",
           (unsigned int)work, (unsigned int)largest,
           (unsigned int)CLOCKS_PER_SEC);
    rc = audible ? 0 : 2;
done:
    VMPU_Exit();
    return rc;
}

static int ferric_legacy_setrate(void *h, int rate, int channels, int bits)
{
    return AU_setrate(h, rate, channels, bits);
}
static struct ferric_xms_ring ferric_ali_ring, ferric_note_ring, ferric_alt_ring;
static struct ferric_xms_ring *ferric_loading_bank = &ferric_note_ring;
static int ferric_bank_disjoint(const struct ferric_xms_ring *a,
                               const struct ferric_xms_ring *b)
{
    unsigned na = a->kib * 1024U, nb = b->kib * 1024U;
    if (!nb)
        return 1; /* device-free probe has no other allocated bank */
    return (a->physical + na <= b->physical || b->physical + nb <= a->physical) &&
           (a->map.address + a->map.size - 1U < b->map.address ||
            b->map.address + b->map.size - 1U < a->map.address);
}

/* Allocation, file reads and SF2 compilation occur before any audio IRQ. */
static void ferric_live_mark(unsigned slot, const char *step)
{
    printf("ALIPAIR: slot=%u %s\\n",slot,step);
    fflush(stdout);
}

#define FERRIC_LIVE_KIB (ferric_bank_limit / 1024U + FXMS_GAP_KIB)
static int ferric_pin_pcm(void)
{
    return ferric_live_requested ?
        ferric_xms_pin_size_report(&ferric_ali_ring, FXMS_KIB, FXMS_GAP_KIB,
                                   ferric_live_mark, 0) :
        ferric_xms_pin(&ferric_ali_ring);
}

static uint8_t *ferric_alloc_bank(uint32_t size)
{
    struct ferric_xms_ring *r = ferric_loading_bank;
    int rc;
    if (size < ASB_HEADER || size > ferric_bank_limit) {
        printf("ALISF: prepared bank needs %lu bytes, limit %lu\\n",
               (unsigned long)size,(unsigned long)ferric_bank_limit);
        return 0;
    }
    /* Two small adjacent banks must not share an HDPMI mapping page. */
    if (ferric_live_requested) {
        rc = ferric_xms_pin_size_report(r, ferric_bank_limit / 1024U, FXMS_GAP_KIB,
                                       ferric_live_mark,
                                       r == &ferric_alt_ring ? 2U : 1U);
    } else
        rc = ferric_xms_pin_size(r, ((size + 4095U) / 4096U) * 4U);
    if (rc) {
        printf("ALIBANK: slot %u XMS refusal %d\\n",
               r == &ferric_alt_ring ? 2U : 1U,rc);
        return 0;
    }
    if ((r->physical & 4095U) || (r->map.address & 4095U) ||
        !ferric_bank_disjoint(r, &ferric_ali_ring) ||
        (r == &ferric_alt_ring && !ferric_bank_disjoint(r, &ferric_note_ring))) {
        printf("ALIBANK: slot %u mapping not independent\\n",
               r == &ferric_alt_ring ? 2U : 1U);
        return 0;
    }
    return NearPtr(r->map.address);
}

struct ferric_sf_input { FILE *file; unsigned remaining; };
static int ferric_sf_read(void *opaque, void *dst, unsigned size)
{
    struct ferric_sf_input *src = opaque;
    unsigned got;
    if (size > src->remaining)
        return 0;
    got = fread(dst,1,size,src->file);
    src->remaining -= got;
    return got;
}
static int ferric_sf_skip(void *opaque, unsigned size)
{
    struct ferric_sf_input *src = opaque;
    if (size > src->remaining || fseek(src->file,(long)size,SEEK_CUR))
        return 0;
    src->remaining -= size;
    return 1;
}

static int ferric_load_bank(const char *path, int direct_sf2,
                            const uint8_t **bank, unsigned *bytes)
{
    FILE *file = fopen(path, "rb");
    long size;
    uint8_t *data;
    int ok = 0;
    if (!file)
        return 0;
    if (fseek(file,0L,SEEK_END) || (size = ftell(file)) < 12 ||
        fseek(file,0L,SEEK_SET))
        goto done;
    if ((unsigned long)size > ferric_bank_limit) {
        printf("ALISF: input is %lu bytes, limit %lu\\n",
               (unsigned long)size,(unsigned long)ferric_bank_limit);
        goto done;
    }
    if (direct_sf2) {
        struct ferric_sf_input input;
        struct tsf_stream stream;
        input.file = file;
        input.remaining = (unsigned)size;
        stream.data = &input;
        stream.read = ferric_sf_read;
        stream.skip = ferric_sf_skip;
        if (!ferric_sf_compile(&stream, ferric_alloc_bank, bytes))
            goto done;
        data = NearPtr(ferric_loading_bank->map.address);
    } else {
        data = ferric_alloc_bank((unsigned)size);
        if (!data || fread(data,1,(unsigned)size,file) != (unsigned)size ||
            !asb_validate(data,(unsigned)size))
            goto done;
        *bytes = (unsigned)size;
    }
    *bank = data;
    ok = 1;
done:
    fclose(file);
    return ok;
}
#include "ali_live_load.h"
static struct {
    void *owner;
    unsigned bytes, period, rate, channels, bits;
} ferric_ali_pcm;

/* MAIN owns the memory receipt; AU_CARDS.C owns the private output
 * layout. Do not pass a ring pointer into an unadmitted card. */
static int ferric_ali_prepare_rate(void *h, int rate, int channels, int bits)
{
    if (!h || ferric_ali_pcm.owner ||
        channels != 2 || bits != 16 || ferric_pin_pcm())
        return 0;
    memset(NearPtr(ferric_ali_ring.map.address), 0, FXMS_BYTES);
    ferric_ali_pcm.owner = h;
    ferric_ali_pcm.bytes = FXMS_BYTES;
    ferric_ali_pcm.period = FXMS_BYTES / 2;
    ferric_ali_pcm.rate = rate;
    ferric_ali_pcm.channels = channels;
    ferric_ali_pcm.bits = bits;
    if (ferric_native_requested) {
        if (!ferric_native_buffer(h, ferric_ali_ring.physical,
                                  NearPtr(ferric_ali_ring.map.address),
                                  FXMS_BYTES, FXMS_BYTES / 2))
            return 0;
        if (ferric_native_midi_requested) {
            if (rate != 48000)
                return 0;
            if (ferric_sf_path || ferric_bank_path) {
                if (!ferric_load_bank(ferric_sf_path ? ferric_sf_path : ferric_bank_path,
                                      ferric_sf_path != NULL, &ferric_bank_data, &ferric_bank_bytes)) {
                    printf("ALISF: bank unavailable or invalid; not installed\\n");
                    return 0;
                }
            } else if (!(ferric_live_requested ? ferric_alloc_bank(ASB_HEADER) :
                               (ferric_xms_pin(&ferric_note_ring) ? NULL :
                                NearPtr(ferric_note_ring.map.address))) ||
                       !ali_builtin_bank(NearPtr(ferric_note_ring.map.address), FXMS_BYTES))
                return 0;
            if (ferric_live_requested) {
                uint8_t *spare;
                ferric_loading_bank = &ferric_alt_ring;
                spare = ferric_alloc_bank(ASB_HEADER);
                ferric_loading_bank = &ferric_note_ring;
                if (!spare) return 0;
            }
            if (ferric_alt_path) {
                int ready;
                ferric_loading_bank = &ferric_alt_ring;
                ready = ferric_load_bank(ferric_alt_path, 1, &ferric_alt_data, &ferric_alt_bytes);
                ferric_loading_bank = &ferric_note_ring;
                if (!ready) {
                    printf("ALIBANK: slot 2 unavailable; not installed\\n");
                    return 0;
                }
            }
        }
        if (ferric_native_note_requested) {
            unsigned i;
            volatile short *wave;
            if (rate != 48000 || ferric_xms_pin(&ferric_note_ring))
                return 0;
            wave = NearPtr(ferric_note_ring.map.address);
            /* Low-amplitude synthetic triangle, three cycles per loop. */
            for (i = 0; i < 256; i++) {
                unsigned t = (i * 3U) & 255U;
                wave[i] = (short)((int)(t < 128 ? t : 255U - t) * 32 - 2032);
            }
        }
        return AU_setrate(h, rate, channels, bits); /* software-only native rate hook */
    }
    return rate;
}

static int ferric_ali_ring_ready(void *h)
{
    return ferric_native_selected(h) && h == ferric_ali_pcm.owner &&
        ferric_ali_pcm.bytes == FXMS_BYTES && ferric_ali_pcm.period == FXMS_BYTES / 2 &&
        ferric_ali_ring.state == FXMS_PINNED &&
        ferric_xms_info(&ferric_ali_ring.xms, ferric_ali_ring.handle, 1,
                        FXMS_KIB + (ferric_live_requested ? FXMS_GAP_KIB : 0));
}
/* The first hardware candidate has no live unload or restart. */
static int ferric_ali_stop(void *h) { (void)h; return 0; }
static unsigned ferric_loader_pic_mask(void *h) { (void)h; return PIC_GetIRQMask(); }
static void ferric_loader_pic_unmask(void *h, unsigned irq)
{
    (void)h;
    PIC_UnmaskIRQ(irq);
}
static void ferric_loader_pic_remask(void *h, unsigned irq)
{
    (void)h;
    /* Not the only device on IRQ11. Keep the ring and hook if readback
     * fails, but do not disable other devices as part of error handling. */
    (void)irq;
}
static void ferric_ali_release(void *h)
{
    /* The loader only calls this after a clean, never-armed close. */
    if (h == ferric_ali_pcm.owner && ferric_alt_ring.state == FXMS_PINNED)
        (void)ferric_xms_unpin(&ferric_alt_ring);
    if (h == ferric_ali_pcm.owner && ferric_note_ring.state == FXMS_PINNED)
        (void)ferric_xms_unpin(&ferric_note_ring);
    if (h == ferric_ali_pcm.owner && ferric_ali_ring.state == FXMS_PINNED &&
        !ferric_xms_unpin(&ferric_ali_ring))
        memset(&ferric_ali_pcm, 0, sizeof(ferric_ali_pcm));
}
static struct ferric_loader_gate ferric_gate = { FERRIC_IDLE };
static int ferric_selected;
static int ferric_int31_installed;
''')
    text = once(text, '\t_UninstallInt31(); /* must be called before SNDISR_Exit() */',
                '''    if (!ferric_selected || ferric_int31_installed)
        _UninstallInt31(); /* must be called before SNDISR_Exit() */''')
    text = once(text, '\tAU_close( gm.hAU );\n\tReleaseRes();', '''    if (ferric_selected) {
        if (!ferric_close_boot(&ferric_gate, ferric_ali_stop, gm.hAU)) {
            printf("Ferric audio: stop not verified; unload refused\\n");
            return;
        }
    } else {
        AU_close( gm.hAU );
    }
    ReleaseRes();
    if (ferric_selected)
        ferric_ali_release(gm.hAU);''')
    text = once(text, '    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;',
                '''    if (argc == 2 && (!strncmp(argv[1], "/FMIX16:", 8) ||
                      !strncmp(argv[1], "/FMIX64:", 8))) {
        bOMode = OM_DOS;
        return ferric_mix_bench(argv[1] + 8, argv[1][5] == '1' ? 16 : 64);
    }
    if (argc == 2 && !strncmp(argv[1], "/FSFTEST:", 9)) {
        int rc;
        bOMode = OM_DOS;
        rc = ferric_soundfont_probe(argv[1] + 9);
        if (rc)
            printf("FERRIC-SF-REFUSED %d\\n", rc);
        else
            printf("FERRIC-SF-RENDER-PASS\\n");
        return rc;
    }
    if (argc == 2 && !strncmp(argv[1], "/FASFCHECK:", 11)) {
        int ok;
        bOMode = OM_DOS;
        ok = ferric_load_bank(argv[1] + 11, 1, &ferric_bank_data, &ferric_bank_bytes);
        if (ok) {
            ferric_loading_bank = &ferric_alt_ring;
            ok = ferric_load_bank(argv[1] + 11, 1, &ferric_alt_data, &ferric_alt_bytes);
            ferric_loading_bank = &ferric_note_ring;
            if (ferric_alt_ring.state == FXMS_PINNED &&
                ferric_xms_unpin(&ferric_alt_ring))
                ok = 0;
        }
        if (ferric_note_ring.state == FXMS_PINNED &&
            ferric_xms_unpin(&ferric_note_ring))
            ok = 0;
        printf(ok ? "ALISF: paired direct load PASS\\n" : "ALISF: direct load refused\\n");
        return ok ? 0 : 1;
    }
    if (argc == 2 && !strncmp(argv[1], "/FLOAD:", 7)) {
        bOMode = OM_DOS;
        return ferric_foreground_bank(argv[1] + 7);
    }
#ifdef FERRIC_PAIR_TSR_TEST
    if (argc == 2 && (!strncmp(argv[1], "/FPAIRTSR:", 10) ||
                      !strncmp(argv[1], "/FPAIRTSR32:", 12))) {
        unsigned prefix = argv[1][9] == ':' ? 10 : 12;
        if (prefix == 12) ferric_bank_limit = ASB_MAX_BYTES;
        bOMode = OM_DOS;
        _linear_rmstack = _get_linear_rmstack(&rmstksel);
        if (ferric_live_pair_probe(argv[1] + prefix, 1))
            return 1;
        ferric_live_mark(0, "tsr-enter");
        goto ferric_pair_tsr;
    }
#endif
    if (argc == 2 && !strncmp(argv[1], "/FLIVEPAIR32:", 13)) {
        bOMode = OM_DOS;
        ferric_bank_limit = ASB_MAX_BYTES;
        return ferric_live_pair_probe(argv[1] + 13, 0);
    }
    if (argc == 2 && !strncmp(argv[1], "/FLIVEPAIR:", 11)) {
        bOMode = OM_DOS;
        return ferric_live_pair_probe(argv[1] + 11, 0);
    }
    if (argc == 2 && !strncmp(argv[1], "/FLIVECHECK:", 12)) {
        bOMode = OM_DOS;
        return ferric_live_copy_probe(argv[1] + 12);
    }
    /* Check the actual protected-mode XMS path; no device is selected. */
    if (argc == 2 && !strcmp(argv[1], "/FXMSTEST")) {
        int rc;
        bOMode = OM_DOS;
        rc = ferric_xms_probe();
        if (!rc) {
            unsigned local = 0;
            int rate = ferric_ali_prepare_rate(&local, 44100, 2, 16);
            if (rate != 44100 || ferric_ali_pcm.owner != &local ||
                ferric_ali_pcm.bytes != FXMS_BYTES || ferric_ali_pcm.period != FXMS_BYTES / 2 ||
                ferric_ali_pcm.channels != 2 || ferric_ali_pcm.bits != 16)
                rc = 13;
            if (!rc) {
                const unsigned char *pcm = NearPtr(ferric_ali_ring.map.address);
                if (pcm[0] || pcm[FXMS_BYTES - 1])
                    rc = 13;
            }
            ferric_ali_release(&local);
            if (ferric_ali_ring.state != FXMS_EMPTY || ferric_ali_pcm.owner || ferric_ali_pcm.bytes)
                rc = 14;
        }
        if (rc)
            printf("FERRIC-XMS-RING-REFUSED %d\\n", rc);
        else
            printf("FERRIC-XMS-RING-PASS\\n");
        return rc;
    }
    /* The offline check exits before any device detection or I/O. */
    if (argc == 2 && !strcmp(argv[1], "/FGTEST")) {
        int rc;
        bOMode = OM_DOS;
        rc = ferric_loader_test();
        if (!rc)
            printf("FERRIC-LOADER-GUARD-PASS\\n");
        return rc;
    }
    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;''')
    text = once(text, '    AU_setmixer_init( gm.hAU );\n\n    AU_setmixer_outs( gm.hAU, MIXER_SETMODE_ABSOLUTE, gvars.vol * 100/9 );',
                '''    ferric_selected = ferric_native_selected(gm.hAU);
    /* Do not call codec mixer callbacks before admitting the guarded card. */
    if (!ferric_selected) {
        AU_setmixer_init( gm.hAU );
        AU_setmixer_outs( gm.hAU, MIXER_SETMODE_ABSOLUTE, gvars.vol * 100/9 );
    }''')
    text = once(text, '    gvars.freq = AU_setrate( gm.hAU, gvars.freq, HW_CHANNELS, HW_BITS );',
                '''    {
        int rate = ferric_prepare_rate(ferric_selected, ferric_legacy_setrate,
                                       ferric_ali_prepare_rate, gm.hAU,
                                       gvars.freq, HW_CHANNELS, HW_BITS);
        if (ferric_selected && !rate)
            goto errexit;
        gvars.freq = rate;
    }''')
    text = once(text, '    gm.bISR = SNDISR_Init( gm.hAU, gvars.vol * 256/9 );',
                '''    if (ferric_selected) {
        if (gvars.soundfont && gvars.mpu != 0x330 && gvars.mpu != 0x300) {
            printf("Ferric audio: /SF requires /P330 or /P300\\n");
            goto errexit;
        }
        VMPU_Init(gvars.freq);
        if (gvars.soundfont && (!tsfrenderer || tsf_get_presetcount(tsfrenderer) <= 0)) {
            printf("Ferric audio: requested SoundFont unavailable; not installed\\n");
            goto errexit;
        }
    }
    if (ferric_selected) {
        unsigned irq = AU_getirq(gm.hAU);
        unsigned mask = PIC_GetIRQMask();
        if (!ferric_irq_masked(irq, mask)) {
            printf("ALINATIVE: fail=pre-isr irq=%u pic=%04x\\n", irq, mask);
            goto errexit;
        }
    }
    gm.bISR = SNDISR_Init( gm.hAU, gvars.vol * 256/9 );
    if (ferric_selected) {
        unsigned irq, mask;
        if (!gm.bISR) {
            printf("ALINATIVE: fail=isr-init\\n");
            goto errexit;
        }
        irq = AU_getirq(gm.hAU);
        mask = PIC_GetIRQMask();
        if (!ferric_irq_masked(irq, mask)) {
            printf("ALINATIVE: fail=post-isr irq=%u pic=%04x\\n", irq, mask);
            goto errexit;
        }
    }''')
    text = once(text, '    VMPU_Init( gvars.freq );',
                '''    if (!ferric_selected)
        VMPU_Init( gvars.freq );''')
    text = once(text, '        printf("Unable to install IO port traps\\n");',
                '''        if (ferric_selected)
            printf("ALINATIVE: fail=trap-install rm=%u pm=%u\\n",
                   (unsigned)gvars.rm, (unsigned)gvars.pm);
        printf("Unable to install IO port traps\\n");''')
    text = once(text, '        _InstallInt31( &gvars );\n        PIC_UnmaskIRQ( AU_getirq( gm.hAU ) );\n        AU_start( gm.hAU );',
                '''        if (ferric_selected) {
            unsigned ready = gm.bISR ? FERRIC_ISR_READY : 0;
            unsigned irq = AU_getirq(gm.hAU);
            unsigned mask = PIC_GetIRQMask();
            int arm_rc;
            if (!ferric_irq_masked(irq, mask)) {
                printf("ALINATIVE: fail=post-traps irq=%u pic=%04x\\n", irq, mask);
                goto errexit;
            }
            if (!_InstallInt31(&gvars)) {
                printf("ALINATIVE: fail=int31-install\\n");
                /* A failed composite vector install can be partial. Do
                   not free code or try to restore uncaptured vectors. */
                ferric_gate.phase = FERRIC_HELD;
                goto errexit;
            }
            ferric_int31_installed = 1;
            if (ferric_ali_ring_ready(gm.hAU))
                ready |= FERRIC_PINNED_ROUTE;
            mask = PIC_GetIRQMask();
            if (ferric_irq_masked(irq, mask))
                ready |= FERRIC_IRQ_MASKED;
            arm_rc = ferric_start_checked(&ferric_gate, ready, ferric_native_arm, gm.hAU);
            if (arm_rc != FERRIC_STARTED) {
                printf("ALINATIVE: fail=start rc=%d ready=%x pic=%04x\\n",
                       arm_rc, ready, mask);
                goto errexit;
            }
            if (ferric_native_note_requested) {
                int note;
                if (ferric_note_ring.state != FXMS_PINNED ||
                    !ferric_xms_info(&ferric_note_ring.xms, ferric_note_ring.handle, 1, ferric_note_ring.kib))
                    note = 0;
                else
                    note = ferric_native_note_probe(gm.hAU, ferric_note_ring.physical);
                if (note < 0) {
                    printf("ALINOTE: retained; cold power-off required\\n");
                    goto errexit;
                }
                printf("ALINOTE: %s\\n", note ? "both cursors advanced; voice 1 stopped"
                                                   : "refused or movement not proven");
            }
            if (ferric_native_midi_requested &&
                (ferric_note_ring.state != FXMS_PINNED ||
                 !ferric_xms_info(&ferric_note_ring.xms, ferric_note_ring.handle, 1, ferric_note_ring.kib) ||
                 !(ferric_bank_data ?
                    ferric_native_sf_setup(gm.hAU, ferric_note_ring.physical,
                                           ferric_bank_data, ferric_bank_bytes) :
                    ferric_native_midi_setup(gm.hAU, ferric_note_ring.physical)))) {
                printf("ALIMIDI: hardware bank admission refused\\n");
                goto errexit;
            }
            if (ferric_alt_path &&
                (ferric_alt_ring.state != FXMS_PINNED ||
                 !ferric_xms_info(&ferric_alt_ring.xms, ferric_alt_ring.handle, 1, ferric_alt_ring.kib) ||
                 !ferric_native_sf_second(gm.hAU, ferric_alt_ring.physical,
                                          ferric_alt_data, ferric_alt_bytes))) {
                printf("ALIBANK: slot 2 admission refused\\n");
                goto errexit;
            }
            if (ferric_live_requested &&
                (ferric_note_ring.kib != FERRIC_LIVE_KIB ||
                 ferric_alt_ring.kib != FERRIC_LIVE_KIB ||
                 ferric_note_ring.map.size != ferric_bank_limit ||
                 ferric_alt_ring.map.size != ferric_bank_limit ||
                 ferric_alt_ring.state != FXMS_PINNED ||
                 !ferric_xms_info(&ferric_alt_ring.xms, ferric_alt_ring.handle, 1, FERRIC_LIVE_KIB) ||
                 !ferric_native_sf_live(gm.hAU, ferric_alt_ring.physical,
                      NearPtr(ferric_note_ring.map.address), ferric_note_ring.handle,
                      NearPtr(ferric_alt_ring.map.address), ferric_alt_ring.handle, ferric_bank_limit))) {
                printf("ALIFONT: live bank admission refused\\n");
                goto errexit;
            }
            ferric_native_kick_capture(gm.hAU);
            if (!ferric_finish_irq(&ferric_gate, irq, ferric_loader_pic_mask,
                                   ferric_loader_pic_unmask, ferric_loader_pic_remask,
                                   ferric_native_playing, gm.hAU)) {
                printf("ALINATIVE: fail=irq-delivery\\n");
                goto errexit;
            }
            ferric_native_kick_report();
            if (ferric_native_midi_requested)
                printf("ALIMIDI: hardware bank ready (%s, port 330h)\\n",
                       ferric_sf_path ? "direct SF2" : ferric_bank_path ? "SoundFont ASB1" : "built-in");
            if (ferric_live_requested) printf("ALIFONT: foreground bank loader ready\\n");
            if (ferric_alt_path) printf("ALIBANK: two banks ready, slot 1 active\\n");
        } else {
            _InstallInt31( &gvars );
            PIC_UnmaskIRQ( AU_getirq( gm.hAU ) );
            AU_start( gm.hAU );
        }''')
    text = once(text, 'errexit:\n    ReleaseRes();', '''errexit:
    if (ferric_selected &&
        !ferric_close_boot(&ferric_gate, ferric_ali_stop, gm.hAU)) {
        /* Returning from main would release live DPMI resources. The
           native backend must not substitute a normal exit. */
        printf("Ferric audio: resources held; cold power-off required\\n");
        for (;;) { }
    }
    ReleaseRes();
    if (ferric_selected)
        ferric_ali_release(gm.hAU);''')
    text = once(text, '            argv[i]++;\n            for( j = 0;', '''            argv[i]++;
            if (strlen(argv[i]) == 10 && !memicmp(argv[i], "FALINATIVE", 10)) {
                ferric_native_requested = 1;
                continue;
            }
            if (strlen(argv[i]) == 8 && !memicmp(argv[i], "FALIVE32", 8)) {
                ferric_live_requested = 1;
                ferric_bank_limit = ASB_MAX_BYTES;
                continue;
            }
            if (strlen(argv[i]) == 6 && !memicmp(argv[i], "FALIVE", 6)) {
                ferric_live_requested = 1;
                continue;
            }
            if (strlen(argv[i]) > 6 && !memicmp(argv[i], "FSALT:", 6)) {
                ferric_alt_path = argv[i] + 6;
                continue;
            }
            if (strlen(argv[i]) > 7 && !memicmp(argv[i], "FABANK:", 7)) {
                ferric_bank_path = argv[i] + 7;
                continue;
            }
            if (strlen(argv[i]) == 8 && !memicmp(argv[i], "FALIMIDI", 8)) {
                ferric_native_midi_requested = 1;
                continue;
            }
            if (strlen(argv[i]) == 8 && !memicmp(argv[i], "FALINOTE", 8)) {
                ferric_native_note_requested = 1;
                continue;
            }
            if (strlen(argv[i]) == 9 && !memicmp(argv[i], "FALITRACE", 9)) {
                ferric_native_trace_requested = 1;
                continue;
            }
            if (strlen(argv[i]) == 6 && !memicmp(argv[i], "FNOCLI", 6)) {
                ferric_no_cli_handler = 1;
                continue;
            }
            for( j = 0;''')
    text = once(text, 'PTRAP_Uninstall_PortTraps( gvars.rm, gvars.rm );',
                'PTRAP_Uninstall_PortTraps( gvars.rm, gvars.pm );')
    text = once(text, '    if ( (gm.hAU = AU_init( &gvars ) ) == 0 ) {',
                '''    if (ferric_live_requested && (!ferric_native_midi_requested || ferric_alt_path ||
                                  !gvars.rm || !gvars.pm || gvars.base != 0x220)) {
        printf("ALIFONT: /FALIVE needs hardware MIDI, RM+PM base 220h, no /FSALT\\n");
        goto errexit;
    }
    if (ferric_alt_path && (!ferric_native_midi_requested || !gvars.rm || gvars.base != 0x220)) {
        printf("Ferric audio: /FSALT requires /FALIMIDI and real-mode SB base 220h\\n");
        goto errexit;
    }
    if (ferric_bank_path && !ferric_native_midi_requested) {
        printf("Ferric audio: /FABANK requires /FALIMIDI\\n");
        goto errexit;
    }
    if (ferric_native_midi_requested &&
        (!ferric_native_requested || ferric_native_note_requested || (ferric_bank_path && gvars.soundfont) || gvars.mpu != 0x330)) {
        printf("Ferric audio: /FALIMIDI needs /FALINATIVE /P330; use at most one of /SF or /FABANK; omit /FALINOTE\\n");
        goto errexit;
    }
    if (ferric_native_note_requested && !ferric_native_requested) {
        printf("Ferric audio: /FALINOTE requires /FALINATIVE\\n");
        goto errexit;
    }
    if (ferric_native_requested && driver_name) {
        printf("Ferric audio: /FALINATIVE cannot be combined with /DF\\n");
        goto errexit;
    }
    if (ferric_native_midi_requested) {
        ferric_sf_path = gvars.soundfont;
        gvars.soundfont = NULL; /* VMPU registers ports without software TSF. */
    }
    if ( (gm.hAU = AU_init( &gvars ) ) == 0 ) {''')
    text = once(text, '        if (bOMode & OM_DOS ) bOMode = OM_DIRECT;',
                '''#ifdef FERRIC_PAIR_TSR_TEST
ferric_pair_tsr:
#endif
        if (bOMode & OM_DOS ) bOMode = OM_DIRECT;''')
    text = once(text, "        __dpmi_simulate_real_mode_interrupt(0x21, &r); //won't return on success",
                """        __dpmi_simulate_real_mode_interrupt(0x21, &r); //won't return on success
#ifdef FERRIC_PAIR_TSR_TEST
        return 1;
#endif""")
    main_file.write_bytes(text.replace("\n", "\r\n").encode("ascii"))
    au = root / "src" / "AU_CARDS.C"
    raw = au.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_AU_SHA:
        raise SystemExit("VSBHDA AU_CARDS.C is not the pinned preimage")
    source = raw.decode("ascii").replace("\r\n", "\n")
    source = once(source, '#include "AUISTRUC.H"\n', '#include "AUISTRUC.H"\n#include "ferric_native.c"\n')
    source = once(source, 'int i, err;', 'int i, err = 0;')
    source = once(source, 'for ( ; i < NUMCARDS; i++ ) {\n\t\taui->card_handler = sndcard_info_table[i];',
                  '''for ( ; i < (ferric_native_requested ? 1 : NUMCARDS); i++ ) {
        aui->card_handler = ferric_native_requested ? &native_card_info : sndcard_info_table[i];''')
    source = once(source,
        '\t/* v2.1: for better module isolation call writedata() directly if not defined in card handler */',
        '\tif (ferric_native_selected(aui)) {\n'
        '\t\tsamples = native_refill_limit(aui, samples);\n'
        '\t\tif (!samples) return 0; /* no copy, trace, or producer advance */\n'
        '\t}\n'
        '\tferric_native_trace_pcm(aui, pData, samples << aui->sampleshift_card);\n'
        '\t/* v2.1: for better module isolation call writedata() directly if not defined in card handler */')
    au.write_bytes(source.replace("\n", "\r\n").encode("ascii"))
    sb = root / "src" / "VSB.C"
    raw = sb.read_bytes()
    if hashlib.sha256(raw).hexdigest() != "5abd6ad5e902fbb5c2f5cc89df6cb5ee2e4d2eea9d581592cfd873fc1a549fc7":
        raise SystemExit("VSBHDA VSB.C is not the pinned preimage")
    source = raw.decode("ascii").replace("\r\n", "\n")
    source = once(source, "static uint8_t VSB_Mixer_Read( void )\n",
        "extern int ferric_native_trace_read(void *, unsigned);\n"
        "extern int ferric_native_bank_read(void *, unsigned);\n"
        "static uint8_t VSB_Mixer_Read( void )\n")
    source = once(source, "#ifdef MIXERREADLOG\n",
        "    int ferric_byte = ferric_native_bank_read(vsb.hAU, vsb.MixerRegIndex);\n"
        "    if (ferric_byte >= 0) return (uint8_t)ferric_byte;\n"
        "    ferric_byte = ferric_native_trace_read(vsb.hAU, vsb.MixerRegIndex);\n"
        "    if (ferric_byte >= 0) return (uint8_t)ferric_byte;\n"
        "#ifdef MIXERREADLOG\n")
    source = once(source, "static void VSB_Mixer_Write( uint8_t value )\n",
        "extern int ferric_native_bank_write(void *, unsigned, unsigned);\n"
        "static void VSB_Mixer_Write( uint8_t value )\n")
    source = once(source, "#ifdef MIXERWRITELOG\n",
        "    if (ferric_native_bank_write(vsb.hAU, vsb.MixerRegIndex, value)) return;\n"
        "#ifdef MIXERWRITELOG\n")
    sb.write_bytes(source.replace("\n", "\r\n").encode("ascii"))

    patch_vmpu(root / "src" / "VMPU.C")
    isr = root / "src" / "SNDISR.C"
    data = isr.read_bytes()
    if hashlib.sha256(data).hexdigest() != VSBHDA_SNDISR_SHA:
        raise SystemExit("VSBHDA SNDISR.C is not the pinned preimage")
    code = data.decode("ascii").replace("\r\n", "\n")
    code = once(code, "static int SNDISR_Interrupt( void )", "extern void ferric_native_midi_tick(void *);\n\nstatic int SNDISR_Interrupt( void )")
    code = once(code, "    if( !AU_isirq( isr.hAU ) )\n        return(0);",
                "    if( !AU_isirq( isr.hAU ) )\n        return(0);\n    ferric_native_midi_tick(isr.hAU);")
    code = once(code, "isrexit:\n    PIC_SendEOI( isr.SndIrq );",
                "isrexit:\n#if SETIF\n    _disable_ints();\n#endif\n    PIC_SendEOI( isr.SndIrq );")
    isr.write_bytes(code.replace("\n", "\r\n").encode("ascii"))

    patch_config(root)
    patch_virq(root / "src" / "VIRQ.C")
    patch_rmcode1(root / "src" / "RMCODE1.ASM")
    patch_ptrap(root / "src" / "PTRAP.C")
    patch_stackisr(root / "src" / "STACKISR.ASM")

    tsf = root / "src" / "TSF.C"
    raw = tsf.read_bytes()
    if hashlib.sha256(raw).hexdigest() != "a787738dbda77fa5a2fc98730d5dfa5e7f886aa8df0ad41e7bcc6cbecf13fb7d":
        raise SystemExit("VSBHDA TSF.C is not the pinned preimage")
    source = raw.decode("ascii").replace("\r\n", "\n")
    source = once(source, '#include "tsf/TSF.H"\n', '#include "tsf/TSF.H"\n#include "sf2ali_dos.h"\n')
    tsf.write_bytes(source.replace("\n","\r\n").encode("ascii"))

    for name in ("ferric_loader_gate.h", "ferric_loader_test.h", "ferric_xms_probe.h",
                 "ferric_native.c", "ali_voice0.c", "ali_voice0.h",
                 "ali_voice0_pm.c", "ali_voice0_pm.h", "ali_synth_probe.h", "alilease.h",
                 "ali_midi_policy.h", "ali_midi_bank.h", "ali_midi_stream.h", "ali_sf_bank.h", "ali_hw_midi.c", "sf2ali_core.h", "sf2ali_dos.h", "ali_live_load.h"):
        shutil.copyfile(Path(__file__).parent / name, root / "src" / name)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
