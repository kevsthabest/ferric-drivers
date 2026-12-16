/* SPDX-License-Identifier: GPL-2.0-only */
#include "gf1/gf1.c"
#include "gf1/trap_bridge.h"
#include "gf1/probe_blob.h"
extern uint32_t dwDS;
static unsigned probe_stack_selector(void);
#pragma aux probe_stack_selector = \
    "xor eax,eax" "mov ax,ss" value [eax] modify exact [eax]

static uint32_t probe_alloc(int *);
#pragma aux probe_alloc = \
    "mov bx,40h" "mov ax,0100h" "int 31h" "jnc short probe_alloc_ok" \
    "xor eax,eax" "jmp short probe_alloc_done" \
    "probe_alloc_ok:" "movzx edx,dx" "mov [esi],edx" "movzx eax,ax" "shl eax,4" \
    "probe_alloc_done:" \
    parm [esi] value [eax] modify exact [eax ebx edx]


static struct gf1_guest gus;
static uint8_t sample_ram[GF1_RAM_BYTES];
static unsigned pm_words, rm_words;

int ferric_gus_transport(unsigned rm, uint16_t port, unsigned flags, uint32_t *value)
{
    unsigned width;
    if (rm) width = (flags & 0x10) ? 4 : (flags & 8) ? 2 : 1;
    else {
        if (flags & 8) return 0; /* The fixture issues only scalar instructions. */
        width = (flags & 0x20) ? 4 : (flags & 0x10) ? 2 : 1;
    }
    if (!gf1_trap_bridge(&gus,port,width,flags & TRAPF_OUT,value)) return 0;
    if (width==2) {
        if (rm) ++rm_words;
        else ++pm_words;
    }
    return 1;
}
static int no_claim(void *ctx, unsigned port)
{
    (void)ctx; (void)port;
    return 0; /* Isolated fixture registers no other ranges. */
}
static uint8_t never_called(uint16_t port, uint8_t value, uint16_t flags)
{
    (void)port; (void)value; (void)flags;
    return 0xff;
}
static const PORT_TRAP_HANDLER ports[] = {
    never_called,never_called,never_called,never_called,never_called
};
static void out_byte(unsigned, unsigned);
#pragma aux out_byte = "out dx,al" parm [edx] [eax] modify exact []
static void out_word(unsigned, unsigned);
#pragma aux out_word = "out dx,ax" parm [edx] [eax] modify exact []
static unsigned in_word(unsigned);
#pragma aux in_word = "xor eax,eax" "in ax,dx" parm [edx] value [eax] modify exact [eax]

static int ferric_gus_rehearse(int rm)
{
    int stack_sel=-1, code_sel=-1, active=0, stage=1;
    uint32_t lin;
    __dpmi_regs r;
    _linear_psp = _get_linear_psp();
    __djgpp_stack_top = _get_stack_top();
    dwDS = probe_stack_selector();
    if (!dwDS || !__djgpp_stack_top) goto done;
    _linear_rmstack = probe_alloc(&stack_sel);
    if (!_linear_rmstack || !gf1_guest_init(&gus,1,no_claim,NULL,sample_ram,sizeof(sample_ram)) ||
        !PTRAP_AddRange(0x342,0x2f,ports)) goto done;
    stage=2;
    if (rm) {
        if (PTRAP_GetQEMMVersion() < 0x703 || !PTRAP_Init_RM()) goto done;
    } else if (!PTRAP_DetectHDPMI()) goto done;
    stage=3;
    active=1;
    if (!PTRAP_Install_PortTraps(rm,!rm)) goto done;
    stage=4;
    if (rm) {
        lin=probe_alloc(&code_sel);
        if (!lin) goto done;
        memcpy(NearPtr(lin),gus_blob,sizeof(gus_blob));
        memset(&r,0,sizeof(r));
        r.x.cs=(uint16_t)(lin>>4);
        r.x.flags=0x202;
        if (__dpmi_simulate_real_mode_procedure_retf(&r) ||
            r.x.ax!=0x4755 || rm_words!=4) goto done;
    } else {
        out_byte(0x343,0x4c);
        out_word(0x344,0x0700);
        if (in_word(0x344)!=0x0100) goto done;
        out_word(0x344,0x0700);
        if (in_word(0x344)!=0x0700 || pm_words!=4) goto done;
    }
    stage=0;
done:
    if (active && !PTRAP_Uninstall_PortTraps(rm,!rm)) {
        puts("GUSPROBE: trap restore failed");
        for (;;) {}
    }
    if (code_sel>=0 && __dpmi_free_dos_memory(code_sel)) stage=5;
    if (stack_sel>=0 && __dpmi_free_dos_memory(stack_sel)) stage=5;
    if (stage) printf("GUSPROBE: %s stage=%d words=%u FAIL\n",
                     rm?"QPI":"HDPMI",stage,rm?rm_words:pm_words);
    else puts(rm?"GUSPROBE: QPI word PASS":"GUSPROBE: HDPMI word PASS");
    return stage!=0;
}
