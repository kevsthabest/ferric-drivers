#!/usr/bin/env python3
"""Wire the fallible lifecycle into the pinned VSBHDA review build only."""
import hashlib
import shutil
import sys
from pathlib import Path

VSBHDA_MAIN_SHA = "7546e865d809e3d8c27c771537dc2d65bf18c9956df30af0e20a3554e6f7ffa7"


def once(text, old, new):
    if text.count(old) != 1:
        raise SystemExit(f"unexpected VSBHDA loader source at {old.splitlines()[0]}")
    return text.replace(old, new, 1)


def main(root):
    main_file = root / "src" / "MAIN.C"
    raw = main_file.read_bytes()
    if hashlib.sha256(raw).hexdigest() != VSBHDA_MAIN_SHA:
        raise SystemExit("VSBHDA MAIN.C is not the pinned preimage")
    text = raw.decode("ascii").replace("\r\n", "\n")
    text = once(text, '#include "AU_CARDS.H"\n', '''#include "AU_CARDS.H"
#include "ferric_loader_test.h"
#include "ferric_xms_probe.h"
#include "AUISTRUC.H"

/* Review build only. The native backend has not been admitted. These hooks
 * must be supplied by a distinct, reviewed integration before any device
 * session uses the guarded branch. */
static int ferric_ali_selected(void *h) { (void)h; return 0; }
static int ferric_legacy_setrate(void *h, int rate, int channels, int bits)
{
    return AU_setrate(h, rate, channels, bits);
}
static struct ferric_xms_ring ferric_ali_ring;

/* Prepare real locked memory and VSBHDA software format state only. */
static int ferric_ali_prepare_rate(void *h, int rate, int channels, int bits)
{
    struct audioout_info_s *aui = h;
    if (!aui || aui->card_pDmaBuffer || aui->card_dmasize ||
        channels != 2 || bits != 16 || ferric_xms_pin(&ferric_ali_ring))
        return 0;
    aui->card_pDmaBuffer = NearPtr(ferric_ali_ring.map.address);
    memset(aui->card_pDmaBuffer, 0, FXMS_BYTES);
    aui->card_dmasize = FXMS_BYTES;
    aui->card_buffers = 2;
    aui->card_period_size = FXMS_BYTES / 2;
    aui->freq_card = rate;
    aui->chan_card = channels;
    aui->bits_card = bits;
    aui->sampleshift_card = 1;
    aui->card_wave_id = WAVEID_PCM_SLE;
    aui->card_bytespersign = 4;
    return rate;
}

/* Native owner must still bind this receipt to the exact route and ISR. */
static int ferric_ali_ring_ready(void *h) { (void)h; return 0; }
static int ferric_ali_arm(void *h) { (void)h; return FERRIC_CLEAN_REFUSAL; }
static int ferric_ali_stop(void *h) { (void)h; return 0; }
static int ferric_ali_publish_playing(void *h) { (void)h; return 0; }
static unsigned ferric_loader_pic_mask(void *h) { (void)h; return PIC_GetIRQMask(); }
static void ferric_loader_pic_unmask(void *h, unsigned irq)
{
    (void)h;
    PIC_UnmaskIRQ(irq);
}
static void ferric_loader_pic_remask(void *h, unsigned irq)
{
    (void)h;
    PIC_SetIRQMask(PIC_GetIRQMask() | (1U << irq));
}
static void ferric_ali_release(void *h)
{
    struct audioout_info_s *aui = h;
    /* The loader only calls this after a clean, never-armed close. */
    if (ferric_ali_ring.state == FXMS_PINNED && !ferric_xms_unpin(&ferric_ali_ring) && aui) {
        aui->card_pDmaBuffer = NULL;
        aui->card_dmasize = 0;
    }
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
                '''    /* Check the actual protected-mode XMS path; no device is selected. */
    if (argc == 2 && !strcmp(argv[1], "/FXMSTEST")) {
        int rc;
        bOMode = OM_DOS;
        rc = ferric_xms_probe();
        if (!rc) {
            struct audioout_info_s local = {0};
            int rate = ferric_ali_prepare_rate(&local, 44100, 2, 16);
            if (rate != 44100 || local.card_handler || !local.card_pDmaBuffer ||
                local.card_dmasize != FXMS_BYTES || local.card_period_size != FXMS_BYTES / 2 ||
                local.card_buffers != 2 || local.card_bytespersign != 4 ||
                local.card_pDmaBuffer[0] || local.card_pDmaBuffer[FXMS_BYTES - 1])
                rc = 13;
            ferric_ali_release(&local);
            if (ferric_ali_ring.state != FXMS_EMPTY || local.card_pDmaBuffer || local.card_dmasize)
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
                '''    ferric_selected = ferric_ali_selected(gm.hAU);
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
                '''    if (ferric_selected &&
        !ferric_irq_masked(AU_getirq(gm.hAU), PIC_GetIRQMask()))
        goto errexit;
    gm.bISR = SNDISR_Init( gm.hAU, gvars.vol * 256/9 );
    if (ferric_selected &&
        (!gm.bISR || !ferric_irq_masked(AU_getirq(gm.hAU), PIC_GetIRQMask())))
        goto errexit;''')
    text = once(text, '        _InstallInt31( &gvars );\n        PIC_UnmaskIRQ( AU_getirq( gm.hAU ) );\n        AU_start( gm.hAU );',
                '''        if (ferric_selected) {
            unsigned ready = gm.bISR ? FERRIC_ISR_READY : 0;
            unsigned irq = AU_getirq(gm.hAU);
            if (!ferric_irq_masked(irq, PIC_GetIRQMask()))
                goto errexit;
            if (!_InstallInt31(&gvars)) {
                /* A failed composite vector install can be partial. Do
                   not free code or try to restore uncaptured vectors. */
                ferric_gate.phase = FERRIC_HELD;
                goto errexit;
            }
            ferric_int31_installed = 1;
            if (ferric_ali_ring_ready(gm.hAU))
                ready |= FERRIC_PINNED_ROUTE;
            if (ferric_irq_masked(irq, PIC_GetIRQMask()))
                ready |= FERRIC_IRQ_MASKED;
            if (ferric_start_checked(&ferric_gate, ready, ferric_ali_arm, gm.hAU) != FERRIC_STARTED)
                goto errexit;
            if (!ferric_finish_irq(&ferric_gate, irq, ferric_loader_pic_mask,
                                   ferric_loader_pic_unmask, ferric_loader_pic_remask,
                                   ferric_ali_publish_playing, gm.hAU))
                goto errexit;
        } else {
            _InstallInt31( &gvars );
            PIC_UnmaskIRQ( AU_getirq( gm.hAU ) );
            AU_start( gm.hAU );
        }''')
    text = once(text, 'errexit:\n    ReleaseRes();', '''errexit:
    if (ferric_selected &&
        !ferric_close_boot(&ferric_gate, ferric_ali_stop, gm.hAU)) {
        /* Returning from main would release live DPMI resources. The
           unavailable native backend must not substitute a normal exit. */
        printf("Ferric audio: resources held; cold power-off required\\n");
        for (;;) { }
    }
    ReleaseRes();
    if (ferric_selected)
        ferric_ali_release(gm.hAU);''')
    main_file.write_bytes(text.replace("\n", "\r\n").encode("ascii"))
    for name in ("ferric_loader_gate.h", "ferric_loader_test.h", "ferric_xms_probe.h"):
        shutil.copyfile(Path(__file__).parent / name, root / "src" / name)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
