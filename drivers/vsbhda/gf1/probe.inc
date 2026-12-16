/* SPDX-License-Identifier: GPL-2.0-only */
#include "gf1/gf1.c"
#include "gf1/trap_bridge.h"
#include "gf1/probe_blob.h"
#include "gf1/sample_engine.c"
#include "gf1/register_engine.c"
#include "gf1/dma3.c"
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
static struct gf1_dma3 dma;
static uint32_t source;
static unsigned dma_mode, dma_ports_done, output_calls, output_samples;
typedef void (*gus_pcm_writer)(void *, int16_t *, unsigned);
extern void FerricGUS_OutputMix(int16_t *, unsigned, gus_pcm_writer, void *);

unsigned ferric_gus_render(int16_t *pcm, unsigned frames)
{
    return dma_mode ? gf1_sample_mix(&dma.gf1.sample,pcm,frames) : 0;
}
static void check_output(void *ctx, int16_t *pcm, unsigned samples)
{
    if (ctx==pcm) {
        ++output_calls;
        output_samples=samples;
    }
}
static int guest_byte(void *unused, uint32_t address, uint8_t *value)
{
    (void)unused;
    if (address<source || address-source>=3) return 0;
    *value=*(const uint8_t *)NearPtr(address);
    return 1;
}

int ferric_gus_transport(unsigned rm, uint16_t port, unsigned flags, uint32_t *value)
{
    unsigned width;
    if (rm) width = (flags & 0x10) ? 4 : (flags & 8) ? 2 : 1;
    else {
        if (flags & 8) return 0; /* The fixture issues only scalar instructions. */
        width = (flags & 0x20) ? 4 : (flags & 0x10) ? 2 : 1;
    }
    if (dma_mode) {
        uint8_t byte=(uint8_t)*value;
        uint16_t pair=(uint16_t)*value;
        int write=flags & TRAPF_OUT;
        if (width==1 && gf1_dma3_port(&dma,port,write,&byte)) {
            if (!write) *value=(*value & ~UINT32_C(0xff))|byte;
            ++dma_ports_done;
            return 1;
        }
        if (gf1_dma3_gf1(&dma,port,width,write,&pair)) {
            if (!write) {
                uint32_t mask=width==1?UINT32_C(0xff):UINT32_C(0xffff);
                *value=(*value & ~mask)|(pair & mask);
            }
        } else return 0;
    } else if (!gf1_trap_bridge(&gus,port,width,flags & TRAPF_OUT,value)) return 0;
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

static void probe_reg(unsigned reg, unsigned value)
{
    out_byte(0x343,reg);
    out_word(0x344,value);
}

static int play_dma3_fixture(void)
{
    int16_t pcm[8]={100,200,300,400,500,600,700,800};
    out_byte(0x0a,7);
    out_byte(0x0c,0);
    out_byte(0x06,(unsigned)source & 0xff);
    out_byte(0x06,(unsigned)(source>>8) & 0xff);
    out_byte(0x07,2);
    out_byte(0x07,0);
    out_byte(0x82,(unsigned)(source>>16));
    out_byte(0x0b,0x4b);
    out_byte(0x0a,3);
    probe_reg(0x4c,0x700);
    probe_reg(0x4c,0x700);
    probe_reg(0x42,0x20);
    probe_reg(0x41,0x2100);
    if (dma_ports_done!=9 || gf1_dma3_pump(&dma,3)!=3 ||
        !gf1_dma3_take_irq(&dma,0,1) || in_word(0x344)!=0x6000 ||
        !gf1_dma3_eoi(&dma,7) || gf1_dma3_take_irq(&dma,0,1))
        return 0;
    probe_reg(0x01,0x0400);
    probe_reg(0x02,4); probe_reg(0x03,0);
    probe_reg(0x04,4); probe_reg(0x05,0x0600);
    probe_reg(0x0a,4); probe_reg(0x0b,0);
    probe_reg(0x0c,0x0f00); probe_reg(0x09,0xfff0); probe_reg(0x00,0);
    FerricGUS_OutputMix(pcm,4,check_output,pcm);
    return output_calls==1 && output_samples==8 &&
        pcm[0]==100 && pcm[1]==8392 && pcm[2]==300 && pcm[3]==-7792 &&
        pcm[4]==500 && pcm[5]==32767 && pcm[6]==700 && pcm[7]==800;
}

static int ferric_gus_rehearse(int rm, int dma_request)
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
    if (dma_request) {
        source=probe_alloc(&code_sel);
        if (!source || (source & 0xffff)>0xfffd ||
            !PTRAP_AddRange(0x06,3,ports) || !PTRAP_AddRange(0x0a,7,ports) ||
            !PTRAP_AddRange(0x82,1,ports)) goto done;
        memcpy(NearPtr(source),"\x20\xe0\x7f",3);
        gf1_dma3_init(&dma,&gus,guest_byte,NULL);
        dma_mode=1;
    }
    stage=2;
    if (rm) {
        if (PTRAP_GetQEMMVersion() < 0x703 || !PTRAP_Init_RM()) goto done;
    } else if (!PTRAP_DetectHDPMI()) goto done;
    stage=3;
    active=1;
    if (!PTRAP_Install_PortTraps(rm,!rm)) goto done;
    stage=4;
    if (dma_mode) {
        if (!play_dma3_fixture()) goto done;
    } else if (rm) {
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
    else printf("GUSPROBE: %s PASS\n",dma_mode?"HDPMI DMA3 through PCM seam":rm?"QPI word":"HDPMI word");
    return stage!=0;
}
