#!/usr/bin/env python3
"""Mutate only a disposable copy of the pinned VSBHDA probe sources."""
from pathlib import Path

def edit(file, replacements):
    p = Path("src", file)
    data = p.read_bytes()
    src = data.decode("ascii").replace("\r\n", "\n")
    for old, new in replacements:
        if src.count(old) != 1:
            raise SystemExit(f"{file}: unrecognized anchor {old!r}")
        src = src.replace(old, new)
    p.write_bytes(src.replace("\n", "\r\n").encode("ascii") if b"\r\n" in data else src.encode("ascii"))

blob = Path("gusprobe.bin").read_bytes()
assert 0 < len(blob) <= 256
Path("src/gf1/probe_blob.h").write_text(
    "static const uint8_t gus_blob[] = {" + ",".join(map(str,blob)) + "};\n")
edit("MAIN.C", [
    ('uint8_t bOMode;', '''#define GUS_NATIVE_LAUNCHER 0
#include "gf1/probe.inc"
#if GUS_NATIVE_LAUNCHER
static int gus_fd0d_check(void)
{
    extern const char *ferric_native_check_fd0d(int *);
    int status = 0;
    const char *reason = ferric_native_check_fd0d(&status);
    if (!reason)
        return 0;
    if (status)
        printf("GUSALI: %s (status=%d)\\n",reason,status);
    else
        printf("GUSALI: %s\\n",reason);
    return 1;
}
#endif
uint8_t bOMode;'''),
    ('    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;',
     '''#if GUS_NATIVE_LAUNCHER
    bOMode = OM_DOS;
    if (argc == 2 && !strcmp(argv[1], "/FGUSCHECK")) {
        int selector = 0;
        int result;
        _linear_rmstack = _get_linear_rmstack(&selector);
        result = gus_fd0d_check();
        if (selector)
            __dpmi_free_dos_memory(selector);
        _linear_rmstack = 0;
        if (!result)
            printf("GUSALI: %s\\n","FD0D passive readiness confirmed; no SB probe or trap changes");
        return result;
    }
    if (argc < 2 || (strcmp(argv[1], "/FGUSALI") && strcmp(argv[1], "/FGUSALIDMA"))) {
        printf("GUSALI: %s\\n","explicit /FGUSALI required");
        return 1;
    }
    /* Draft ALi route: distinct explicit command, same passive/provider gate.
     * Existing /FGUSALI remains byte-for-byte PIO behavior at runtime. */
    coex_mode=1;
    coex_pm_test=coex_pm_auto=!strcmp(argv[1], "/FGUSALIDMA");
    pio_review=!coex_pm_auto;
    memmove(&argv[1], &argv[2], (argc-1)*sizeof(*argv));
    --argc;
#else
    if (argc == 2 && !strcmp(argv[1], "/FGUSRES")) {
        bOMode = OM_DOS;
        if (ferric_gus_rehearse(0,4)) return 1;
        goto ferric_gus_tsr;
    }
    if (argc == 2 && (!strcmp(argv[1], "/FGUSPM") || !strcmp(argv[1], "/FGUSRM") || !strcmp(argv[1], "/FGUSDMA") || !strcmp(argv[1], "/FGUSWAV") || !strcmp(argv[1], "/FGUSIRQ") || !strcmp(argv[1], "/FGUSSHARED") || !strcmp(argv[1], "/FSBDMA"))) {
        bOMode = OM_DOS;
        return ferric_gus_rehearse(!strcmp(argv[1], "/FGUSRM"), !strcmp(argv[1], "/FGUSWAV") ? 2 : !strcmp(argv[1], "/FGUSIRQ") ? 3 : !strcmp(argv[1], "/FGUSSHARED") ? 5 : !strcmp(argv[1], "/FSBDMA") ? 6 : !strcmp(argv[1], "/FGUSDMA"));
    }
    if (argc > 1 && (!strcmp(argv[1], "/FGUSSB") || !strcmp(argv[1], "/FGUSPIO") ||
                     !strcmp(argv[1], "/FGUSPM7"))) {
        pio_review=!strcmp(argv[1], "/FGUSPIO");
        coex_pm_test=coex_pm_auto=!strcmp(argv[1], "/FGUSPM7"); /* Disposable only. */
        coex_mode=1;
        memmove(&argv[1], &argv[2], (argc-1)*sizeof(*argv));
        --argc;
    } else {
        puts("GUSPROBE: disposable test commands only");
        return 1;
    }
#endif
    bOMode = IsDebuggerPresent() ? OM_DEBUGGER : OM_DOS;'''),
    ('    if ( IsInstalled() ) {\n        printf("SB found - probably VSBHDA already installed\\n" );\n        return(0);\n    }',
     '''#if GUS_NATIVE_LAUNCHER
    /* Never touch the SB DSP reset port to decide whether to proceed. If
     * changing this gate, preserve refusal BEFORE QPI/HDPMI trap probing. */
    if (gus_fd0d_check())
        return 1;
#else
    if ( IsInstalled() ) {
        printf("SB found - probably VSBHDA already installed\\n" );
        return(0);
    }
#endif'''),
    ('    if ( (gm.hAU = AU_init( &gvars ) ) == 0 ) {',
     '''#if GUS_NATIVE_LAUNCHER
    if (!ferric_native_requested || ferric_native_note_requested || gvars.mpu || !gvars.rm ||
        gvars.irq!=5 || gvars.dma!=1 || gvars.hdma!=5 ||
        gvars.base!=0x220 || gvars.type!=6) {
        printf("GUSALI: %s\\n","requires native ALi, QPI real mode, SB16 A220 I5 D1 H5, and /P0");
        return 1;
    }
    printf("GUSALI: %s\\n","checking native ALi admission");
#endif
    if ( (gm.hAU = AU_init( &gvars ) ) == 0 ) {'''),
    ('    VSB_Init( gvars.base, gvars.irq, gvars.dma, gvars.hdma, gvars.type, gm.hAU );',
     '''    if (coex_mode && (!gvars.rm || gvars.mpu || gvars.irq!=5 ||
                       gvars.dma!=1 || gvars.hdma!=5 || gvars.base!=0x220 ||
                       gvars.type!=6 || AU_getirq(gm.hAU)==7 || !gus_coex_prepare())) {
        printf("GUSSB: shared DMA setup refused\\n");
        goto errexit;
    }
    VSB_Init( gvars.base, gvars.irq, gvars.dma, gvars.hdma, gvars.type, gm.hAU );'''),
    ('        if (bOMode & OM_DOS ) bOMode = OM_DIRECT;',
     'ferric_gus_tsr:\n        if (coex_mode) { if (!pio_review && !gus_coex_timer_start()) goto errexit; printf("GUSSB: %s\\n","resident shared-DMA mixer armed"); }\n        if (bOMode & OM_DOS ) bOMode = OM_DIRECT;'),
    ('        __dpmi_free_dos_memory( rmstksel ); /* free _linear_rmstack */',
     '        if (!resident_mode && !coex_mode) __dpmi_free_dos_memory( rmstksel ); /* free _linear_rmstack */'),
])
edit("MAIN.C", [
    ('errexit:\n', 'errexit:\n    if (coex_mode) gus_coex_restore();\n'),
])
edit("PTRAP.C", [
    ('#define MAXRANGES 8', '#define MAXRANGES 10 /* logical ranges, not HDPMI registrations */\n'
     '#define FERRIC_PM_MAXRANGES 8'),
    ('static uint16_t PortState[48]; /* todo: should be allocated dynamically */',
     'static uint16_t PortState[64];'),
    ('static struct ptrap_s ptrap;', 'static struct ptrap_s ptrap;\n'
     'static int ferric_trap_range_overflow;\n'
     'static unsigned ferric_first_dropped_port;\n'
     '#include <stdio.h>'),
    ('    if ( i >= countof(portranges) ) {',
     '    if ( i >= countof(portranges) ) {\n'
     '        if (!ferric_trap_range_overflow) ferric_first_dropped_port = start;\n'
     '        ferric_trap_range_overflow = 1;'),
    ('    struct _hdpmi_traphandler traphandler;\n\n#ifdef DPMI16',
     '    struct _hdpmi_traphandler traphandler;\n\n'
     '    /* Some inherited registrars do not check their AddRange result. */\n'
     '    if (ferric_trap_range_overflow) {\n'
     '        printf("GUS TRAPS: table full at %04x (%u ranges)\\n", ferric_first_dropped_port, (unsigned)ptrap.cntranges);\n'
     '        return false;\n'
     '    }\n\n#ifdef DPMI16'),
    ('    int i;\n    struct _hdpmi_traphandler traphandler;',
     '''    int i, slave = -1, pages = -1;
    unsigned int rm_ports = 0, pm_ranges;
    struct _hdpmi_traphandler traphandler;

    /* Keep each logical handler and each sparse V86 trap unchanged.
     * HDPMI takes contiguous spans. Combine the DMA page ports and slave
     * PIC mask only when no other range would overlap the new span. */
    for (i = 0; i < ptrap.cntranges; ++i) {
        const struct PortRange_s *r = &portranges[i];
        uint32_t bits = r->portmap;
        while (bits) {
            rm_ports += bits & 1u;
            bits >>= 1;
        }
        if (r->start == 0xa1 && r->end == 0xa1 && r->portmap == 1)
            slave = i;
        if (r->start == 0x81 && r->end <= 0x8b &&
            r->portmap && !(r->portmap & ~0x406u))
            pages = i;
    }
    pm_ranges = ptrap.cntranges;
    if (bPM && pm_ranges > FERRIC_PM_MAXRANGES && slave >= 0 && pages >= 0) {
        for (i = 0; i < ptrap.cntranges; ++i) {
            if (i != slave && i != pages &&
                portranges[i].start <= 0xa1 && portranges[i].end >= 0x82)
                break;
        }
        if (i == ptrap.cntranges)
            --pm_ranges;
        else
            slave = pages = -1;
    } else
        slave = pages = -1;
    if ((bRM && rm_ports > countof(PortState)) ||
        (bPM && pm_ranges > FERRIC_PM_MAXRANGES)) {
        printf("GUS TRAPS: capacity refused (RM=%u PM=%u)\\n", rm_ports, pm_ranges);
        return false;
    }
    if (pages >= 0)
        printf("GUS TRAPS: compact PM DMA/PIC (RM=%u PM=%u)\\n", rm_ports, pm_ranges);'''),
    ('        if ( bPM )\n'
     '            if (!(portranges[i].traphdl = _hdpmi_install_trap( portranges[i].start,\n'
     '                                                              portranges[i].end - portranges[i].start + 1,',
     '        if ( bPM && i != slave )\n'
     '            if (!(portranges[i].traphdl = _hdpmi_install_trap( i == pages ? 0x82 : portranges[i].start,\n'
     '                                                              i == pages ? 32 : portranges[i].end - portranges[i].start + 1,'),
    ('    for( i = 0, k = 0; i < ptrap.cntranges; i++ ) {',
     '    for( i = 0, k = 0; i < ptrap.cntranges && k < ptrap.cntports; i++ ) {'),
    ('        for( port = portranges[i].start, v = portranges[i].portmap; v; port++, v >>= 1 ) {',
     '        for( port = portranges[i].start, v = portranges[i].portmap; v && k < ptrap.cntports; port++, v >>= 1 ) {'),
    ('    for( port = pr->start, v = pr->portmap; v; port++, v >>= 1 ) {',
     '    for( port = pr->start, v = pr->portmap; v && idx < countof(PortState); port++, v >>= 1 ) {'),
    ('    if ( bPM ) {\n        /* reset hdpmi=32 option in case it is set */',
     '    if (bRM && (unsigned)ptrap.cntports != rm_ports) return false;\n\n'
     '    if ( bPM ) {\n        /* reset hdpmi=32 option in case it is set */'),
    ('                                                              &traphandler )))\n                return false;',
     '                                                              &traphandler ))) {\n'
     '                printf("GUS TRAPS: HDPMI rejected %04x-%04x (%u of %u)\\n",\n'
     '                       i == pages ? 0x82u : (unsigned)portranges[i].start,\n'
     '                       i == pages ? 0xa1u : (unsigned)portranges[i].end,\n'
     '                       (unsigned)(i + 1), (unsigned)ptrap.cntranges);\n'
     '                return false;\n'
     '            }'),
    ('static void RM_TrapHandler( __dpmi_regs * regs)',
     'extern int ferric_gus_transport(unsigned, uint16_t, unsigned, uint32_t *);\n\n'
     'static void RM_TrapHandler( __dpmi_regs * regs)'),
    ('    uint16_t port = regs->x.dx;\n    int i;',
     '''    uint16_t port = regs->x.dx;
    int i;
    uint32_t value = regs->d.eax;
    if (ferric_gus_transport(1, port, regs->x.cx, &value)) {
        regs->d.eax = value;
        regs->x.flags &= ~CPU_CFLAG;
        return;
    }'''),
    ('''uint8_t PTRAP_PM_TrapHandler( uint16_t port, uint16_t flags, uint8_t value )
////////////////////////////////////////////////////////////////////////////
{
    int i;''',
     '''uint32_t PTRAP_PM_TrapHandler( uint16_t port, uint16_t flags, uint32_t payload )
////////////////////////////////////////////////////////////////////////////
{
    int i;
    uint8_t value = (uint8_t)payload;
    if (ferric_gus_transport(0, port, flags, &payload)) return payload;'''),
])

edit("VSB.C", [
    ('void VSB_Init(int addr, int irq, int ldma, int hdma, int type, void *hAU )',
     '''/* Handler arrays are dense: one function per set bitmap bit.
      * With OPL off the remaining bits are DSP offsets 4,5,6,A,C,E,F. */
static const PORT_TRAP_HANDLER SB_no_opl_ph[] = {
    DSP_Acc04, DSP_Acc05, DSP_Acc06, DSP_Acc0A, DSP_Acc0C, DSP_Acc0E, DSP_Acc0F
};

void VSB_Init(int addr, int irq, int ldma, int hdma, int type, void *hAU )'''),
    ('    PTRAP_AddRange( addr, portmap, SB_ph );',
     '    PTRAP_AddRange( addr, portmap, gvars.opl3 ? SB_ph : SB_no_opl_ph );'),
])

edit("SNDISR.C", [
    ("    if ( VSB_GetIRQStatus() )\n        VIRQ_Invoke();",
     "    if ( VSB_GetIRQStatus() )\n        VIRQ_Invoke();\n\n    ferric_gus_pm_irq7_probe();"),
    ("static int SNDISR_Interrupt( void )", '''/* Disposable GUS fixture. No change to the shipping VSBHDA. */
typedef void (*gus_pcm_writer)(void *, int16_t *, unsigned);
extern unsigned ferric_gus_render(int16_t *, unsigned);
extern void ferric_gus_pm_irq7_probe(void);

void FerricGUS_OutputMix(int16_t *pcm, unsigned frames, gus_pcm_writer write, void *ctx)
{
    unsigned offset=0, mixed;
    while (offset<frames &&
           (mixed=ferric_gus_render(pcm+offset*2,frames-offset))!=0)
        offset+=mixed;
    write(ctx,pcm,frames*2);
}

static void gus_au_write(void *ctx, int16_t *pcm, unsigned samples)
{
    AU_writedata(ctx,pcm,samples);
}

static int SNDISR_Interrupt( void )'''),
    ("    AU_writedata( isr.hAU, isr.pPCM, nSamples * 2 );",
     "    FerricGUS_OutputMix(isr.pPCM,nSamples,gus_au_write,isr.hAU);"),
])

edit("AU_CARDS.C", [
    ('int i, err = 0;', 'extern void ferric_gus_card_probe(const char *, unsigned);\n\tint i, err = 0;'),
    ('if ( (err = aui->card_handler->card_detect(aui)) > 0) {',
     '''err = aui->card_handler->card_detect(aui);
            ferric_gus_card_probe(aui->card_handler->shortname,(unsigned)err);
            if (err > 0) {'''),
])

edit("VIRQ.C", [
    ('static void VPIC_Write(uint16_t port, uint8_t value)',
     'extern int ferric_gus_virtual_pic_eoi(uint16_t, uint8_t);\n\n'
     'static void VPIC_Write(uint16_t port, uint8_t value)'),
    ('    /* port 0x21/0xA1? */',
     '    if (ferric_gus_virtual_pic_eoi(port,value)) return;\n    /* port 0x21/0xA1? */'),
])
