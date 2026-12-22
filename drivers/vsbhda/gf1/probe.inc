/* SPDX-License-Identifier: GPL-2.0-only */
#include "gf1/gf1.c"
#include "gf1/trap_bridge.h"
#include "gf1/probe_blob.h"
#include "gf1/sample_engine.c"
#include "gf1/register_engine.c"
#include "gf1/dma3.c"
#include "VDMA.H"
extern void FerricGus_SharedDMA_Enable(void);
extern int FerricGus_SharedDMA_Ready(unsigned);
extern int8_t VIRQ_Irq;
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


static int probe_vector_get(__dpmi_raddr *);
#pragma aux probe_vector_get = \
    "mov ax,0200h" "mov bl,0fh" "int 31h" \
    "mov [esi],dx" "mov [esi+2],cx" "sbb eax,eax" \
    parm [esi] value [eax] modify exact [eax ebx ecx edx]

static int probe_vector_set(const __dpmi_raddr *);
#pragma aux probe_vector_set = \
    "mov ax,0201h" "mov bl,0fh" "mov dx,[esi]" "mov cx,[esi+2]" \
    "int 31h" "sbb eax,eax" \
    parm [esi] value [eax] modify exact [eax ebx ecx edx]

static int probe_timer_vector_get(__dpmi_raddr *);
#pragma aux probe_timer_vector_get = \
    "mov ax,0200h" "mov bl,1ch" "int 31h" \
    "mov [esi],dx" "mov [esi+2],cx" "sbb eax,eax" \
    parm [esi] value [eax] modify exact [eax ebx ecx edx]

static int probe_timer_vector_set(const __dpmi_raddr *);
#pragma aux probe_timer_vector_set = \
    "mov ax,0201h" "mov bl,1ch" "mov dx,[esi]" "mov cx,[esi+2]" \
    "int 31h" "sbb eax,eax" \
    parm [esi] value [eax] modify exact [eax ebx ecx edx]

static struct gf1_guest gus;
static uint8_t sample_ram[GF1_RAM_BYTES];
static unsigned pm_words, rm_words;
static struct gf1_dma3 dma;
/* Wide PIO slots share the same bounded mixer. Native is review-only;
 * provider admission and DMA policy are unchanged. */
enum { PIO_EXTRA = GF1_PIO_MAX_EXTRA };
static struct gf1_register_engine pio_extra[PIO_EXTRA];
static uint32_t source, irq_code;
static volatile uint8_t *resident_sleep;
static unsigned pio_review, pio_blocker, pio_requested, pio_ramp_advanced;
static uint8_t pio_mix, pio_irq_latch, pio_dma_latch;
static unsigned shared_mode, coex_mode, coex_armed;
static int coex_code_sel=-1;
static __dpmi_raddr coex_old_timer;
static unsigned coex_timer_live, coex_virtual_isr, coex_virtual_eois, coex_pm_upload, coex_width;
static unsigned coex_pm_test, coex_pm_attempt, coex_pm_auto;
static unsigned resident_mode, client_phase, client_completed;
static unsigned irq_mode, delivery_pending, irq_pumps, irq_eois;
static unsigned dma_mode, dma_ports_done, output_calls, output_samples;
typedef void (*gus_pcm_writer)(void *, int16_t *, unsigned);
extern void FerricGUS_OutputMix(int16_t *, unsigned, gus_pcm_writer, void *);

int ferric_gus_virtual_pic_eoi(uint16_t port,uint8_t command)
{
    if (!coex_mode || port!=0x20 || command!=0x67 || !coex_virtual_isr ||
        VIRQ_Irq!=-1) return 0;
    if (!dma.gf1.terminal) {
        coex_virtual_isr=0;
        ++coex_virtual_eois;
        if (resident_sleep) *resident_sleep=1;
        PTRAP_SetPICPortTrap(0);
    }
    return 1; /* Explicit guest IRQ7 EOI is consumed, even if TC is still owed. */
}

/* Disposable PM IRQ experiment. Never choose a stored far selector and
 * never run this from the V86 timer. The DPMI host routes INT 0Fh in the
 * accepted sound-IRQ context; the client checks which handler ran. */
static void coex_pm_dispatch(void);
#pragma aux coex_pm_dispatch = "pushad" "push ds" "push es" "int 0fh" "pop es" "pop ds" "popad" modify exact []
void ferric_gus_pm_irq7_probe(void)
{
    if (pio_review || !coex_mode || !coex_pm_test || !coex_pm_upload ||
        !coex_armed || !dma.gf1.terminal || coex_pm_attempt ||
        coex_virtual_isr || VIRQ_Irq!=-1) return;
    coex_pm_attempt=1;
    coex_virtual_isr=1;
    PTRAP_SetPICPortTrap(1);
    coex_pm_dispatch();
    if (coex_virtual_isr) {
        coex_virtual_isr=0;
        PTRAP_SetPICPortTrap(0);
    }
}

unsigned ferric_gus_render(int16_t *pcm, unsigned frames)
{
    /* The coexistence test requires positive receipt of ordinary PIC EOI. */
    if (coex_mode && !pio_review && !coex_pm_auto && coex_virtual_eois!=1) return 0;
    if (pio_review || coex_pm_auto) {
        uint32_t before=dma.gf1.sample.volume32;
        unsigned n=gf1_pio_mix(&dma.gf1,pio_extra,PIO_EXTRA,pcm,frames);
        if (before!=dma.gf1.sample.volume32) pio_ramp_advanced=1;
        return n;
    }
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
    if (resident_mode && rm && width==1 && port>=0x33a && port<=0x33d) {
        unsigned reply=0;
        if (flags & TRAPF_OUT) {
            if (port==0x33d && (*value & 0xff)==0x51 && !client_phase &&
                client_completed<2 && !delivery_pending) {
                gf1_dma3_init(&dma,&gus,guest_byte,NULL);
                dma_ports_done=irq_pumps=irq_eois=0;
                client_phase=1;
                if (resident_sleep) *resident_sleep=0;
            }
        } else if (port<0x33d) {
            reply=(source >> ((port-0x33a)*8)) & 0xff;
        } else if (!client_phase) {
            reply=0xa7;
        } else if (client_phase==2 && dma_ports_done==9 &&
                   irq_pumps==1 && irq_eois==1 && !delivery_pending) {
            reply=0x51 + client_completed++;
            client_phase=0;
        }
        if (!(flags & TRAPF_OUT)) *value=(*value & ~UINT32_C(0xff))|reply;
        return 1;
    }
    if (irq_mode && rm && width==1 && port==0x33e && !(flags & TRAPF_OUT)) {
        unsigned ready=0;
        if (resident_mode && client_phase!=1) {
            *value &= ~UINT32_C(0xff);
            return 1;
        }
        if (gf1_dma3_pump(&dma,3)==3) ++irq_pumps;
        if (gf1_dma3_take_irq(&dma,0,1)) {
            delivery_pending=1;
            ready=0xa7;
        }
        *value=(*value & ~UINT32_C(0xff))|ready;
        return 1;
    }
    if (irq_mode && rm && width==1 && port==0x33e && (flags & TRAPF_OUT) &&
        (*value & 0xff)==0x67 && delivery_pending) {
        delivery_pending=0;
        if (gf1_dma3_eoi(&dma,7)) {
            ++irq_eois;
            if (resident_mode) {
                client_phase=2;
                if (resident_sleep) *resident_sleep=1;
            }
        }
        return 1; /* Guest EOI never changes physical PIC state. */
    }
    if (width==1 && ((pio_review && port==0x33e) ||
        ((pio_review || coex_pm_auto) && (port==0x240 || port==0x24b)))) {
        uint8_t v=(uint8_t)*value;
        if (flags & TRAPF_OUT) {
            if (port==0x240) pio_mix=v;
            if (port==0x24b) {
                if (pio_mix&0x40) pio_dma_latch=v;
                else pio_irq_latch=v;
            }
        } else {
            v=port==0x240 ? pio_mix : port==0x24b ? (pio_mix&0x40 ? pio_dma_latch : pio_irq_latch)
              : (pio_requested ? 0x80|pio_blocker|(pio_ramp_advanced?0x10:0) : 0);
            *value=(*value & ~UINT32_C(0xff))|v;
        }
        return 1; /* No physical 240h/24Bh configuration writes. */
    }
    if (coex_mode && !pio_review && !rm && width==1 && port==0x33e) {
        if (flags & TRAPF_OUT) {
            if (!coex_armed && (*value & 0xff)==0x71) coex_pm_test=1;
        } else *value=(*value & ~UINT32_C(0xff))|(coex_pm_attempt | (coex_virtual_eois ? 2u : 0u));
        return 1; /* Cooperative disposable client; not a GUS register. */
    }
    if (coex_mode && rm && width==1 && port==0x33e && !(flags & TRAPF_OUT)) {
        unsigned reply=0;
        if (coex_armed && dma.gf1.sample.active) {
#if !GUS_NATIVE_LAUNCHER
            if (coex_pm_auto && coex_pm_upload) {
                /* Cap the lab callback at 2 KiB; preserve the engine slice
                 * limit and stop on short source reads or terminal count. */
                unsigned slices=2048u/GF1_UPLOAD_SLICE;
                while (slices-- && dma.gf1.sample.active)
                    if (gf1_register_pump(&dma.gf1,GF1_UPLOAD_SLICE)!=GF1_UPLOAD_SLICE) break;
            } else
#endif
                gf1_register_pump(&dma.gf1,coex_pm_upload ? 512 : 3);
        }
        if (coex_armed && !coex_pm_upload && !coex_virtual_isr && !coex_virtual_eois &&
            dma.gf1.terminal && VIRQ_Irq==-1) {
            coex_virtual_isr=1;
            PTRAP_SetPICPortTrap(1); /* Reuse stock QPI PIC owner for the V86 ISR only. */
            reply=0xa7;
        }
        *value=(*value & ~UINT32_C(0xff))|reply;
        return 1; /* BIOS timer gateway only; no app handshake/ACK. */
    }
    if (shared_mode==6) return 0; /* stock VDMA only; no GF1 claims */
    if (shared_mode==5) {
        uint16_t pair=(uint16_t)*value;
        unsigned mask=width==1?0xffu:0xffffu;
        int write=flags & TRAPF_OUT;
        int start=coex_mode && write && gus.core.selected==0x41 &&
            ((port==0x344 && width==2 && (pair&0x0100)) ||
             (port==0x345 && width==1 && (pair&1)));
        if (start) {
            uint32_t candidate=VDMA_GetBase(3);
            /* Scratch guest only. Keep the legacy RM fixture at three bytes. */
            unsigned n=rm ? 3 : coex_pm_auto ? VDMA_GetCount(3) : 192;
            int can_repeat=coex_pm_auto && !rm && coex_pm_upload &&
                !coex_virtual_isr && !dma.gf1.sample.active && !dma.gf1.terminal &&
                coex_pm_attempt && coex_virtual_eois==1;
            if (pio_review || !n || n>8195 || (coex_armed && !can_repeat) ||
                !FerricGus_SharedDMA_Ready(n) ||
                candidate<0x5000 || candidate>0xa0000u-n ||
                (candidate&0xffff)>0x10000u-n) return 1;
            source=candidate;
            coex_width=n;
            dma.gf1.count=n;
        }
        if (pio_review && !pio_requested && write && gus.core.selected==0x00 &&
            !gus.core.voice && ((port==0x344 && width==2 && !(pair&0x0300)) ||
             (port==0x345 && width==1 && !(pair&3)))) {
            unsigned flags_hi=width==2 ? pair>>8 : pair;
            pio_requested=1;
            if (flags_hi&~8u) pio_blocker|=2;
            if ((dma.gf1.first|dma.gf1.end)&511u ||
                dma.gf1.current!=dma.gf1.first || dma.gf1.first>=dma.gf1.end)
                pio_blocker|=4;
        }
        if (!((pio_review || coex_pm_auto) ? gf1_pio_access(&dma.gf1,pio_extra,PIO_EXTRA,port,width,write,&pair)
                         : gf1_register_access(&dma.gf1,port,width,write,&pair))) return 0;
        if (start && dma.gf1.sample.active) {
            if (coex_armed) { coex_pm_attempt=0; coex_virtual_eois=0; }
            coex_pm_upload=!rm; /* Lab-only: do not deliver a PM request to the V86 vector. */
            coex_armed=1;
            if (resident_sleep) *resident_sleep=0;
        }
        if (!write) *value=(*value & ~(uint32_t)mask)|(pair & mask);
        return 1;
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
static const PORT_TRAP_HANDLER pio_reg_ports[] = {
    never_called,never_called,never_called,never_called,never_called,never_called
};
static void out_byte(unsigned, unsigned);
#pragma aux out_byte = "out dx,al" parm [edx] [eax] modify exact []
static void out_word(unsigned, unsigned);
#pragma aux out_word = "out dx,ax" parm [edx] [eax] modify exact []
static unsigned in_byte(unsigned);
#pragma aux in_byte = "xor eax,eax" "in al,dx" parm [edx] value [eax] modify exact [eax]
static unsigned in_word(unsigned);
#pragma aux in_word = "xor eax,eax" "in ax,dx" parm [edx] value [eax] modify exact [eax]

static void probe_reg(unsigned reg, unsigned value)
{
    out_byte(0x343,reg);
    out_word(0x344,value);
}

static unsigned blob_word(unsigned offset)
{
    return gus_blob[offset] | ((unsigned)gus_blob[offset+1]<<8);
}

static int guest_irq_read_terminal(void)
{
    __dpmi_regs r;
    __dpmi_raddr old, v;
    unsigned offset=blob_word(4);
    int result;
    if (probe_vector_get(&old)) return 0;
    v.v86.segment=(uint16_t)(irq_code>>4);
    v.v86.offset=(uint16_t)blob_word(2);
    if (probe_vector_set(&v)) return 0;
    memset(&r,0,sizeof(r));
    r.x.flags=0x202;
    result=!__dpmi_simulate_real_mode_interrupt(0x0f,&r) &&
        *(volatile const uint16_t *)NearPtr(irq_code+offset)==0x6000;
    if (probe_vector_set(&old)) {
        printf("GUSPROBE: vector restore failed (%u)\n",(unsigned)0x0f);
        for (;;) {}
    }
    return result;
}

static int guest_timer_irq(void)
{
    __dpmi_raddr old_irq, old_timer, v;
    __dpmi_regs r;
    int result=0;
    if (probe_vector_get(&old_irq) || probe_timer_vector_get(&old_timer) ||
        !old_timer.v86.segment) return 0;
    memcpy(NearPtr(irq_code+blob_word(8)),&old_timer,4);
    v.v86.segment=(uint16_t)(irq_code>>4);
    v.v86.offset=(uint16_t)blob_word(2);
    if (probe_vector_set(&v)) return 0;
    v.v86.offset=(uint16_t)blob_word(6);
    if (!probe_timer_vector_set(&v)) {
        memset(&r,0,sizeof(r));
        r.x.cs=(uint16_t)(irq_code>>4);
        r.x.ip=(uint16_t)blob_word(10);
        r.x.flags=0x202;
        result=!__dpmi_simulate_real_mode_procedure_retf(&r) && r.x.ax==0x4755 &&
            *(volatile const uint16_t *)NearPtr(irq_code+blob_word(4))==0x6000 &&
            *(volatile const uint8_t *)NearPtr(irq_code+blob_word(12))==1 &&
            irq_pumps==1 && irq_eois==1 && !delivery_pending;
        if (probe_timer_vector_set(&old_timer)) for (;;) {}
    }
    if (probe_vector_set(&old_irq)) for (;;) {}
    printf("GUSPROBE: timer IRQ7 counts pump=%u eoi=%u delivered=%u\n",
           irq_pumps,irq_eois,(unsigned)*(volatile const uint8_t *)NearPtr(irq_code+blob_word(12)));
    return result;
}

static int shared_dma_byte(void *unused,uint32_t offset,uint8_t *value)
{
    uint32_t base=VDMA_GetBase(3);
    unsigned n=coex_mode ? coex_width : 3;
    (void)unused;
    if (VDMA_IsMasked(3) || offset!=VDMA_GetPos(3) || offset>=n ||
        (coex_mode && base!=source)) return 0;
    if (coex_mode)
        *value=*(const uint8_t *)NearPtr(base+offset);
    else if (!guest_byte(NULL,base+offset,value)) return 0;
    VDMA_UpdatePos(3,1);
    return 1;
}

static int gus_coex_prepare(void)
{
    if (pio_review) {
        if (!gf1_guest_init(&gus,1,no_claim,NULL,sample_ram,sizeof(sample_ram)) ||
            !PTRAP_AddRange(0x240,0x801,ports) ||
            /* 33Eh diagnostic + 342h/343h/344h/345h/347h (six bits).
             * Keep a slot for the DSP after PIC and DMA registration. */
            !PTRAP_AddRange(0x33e,0x2f1,pio_reg_ports)) return 0;
        gf1_register_engine_init(&dma.gf1,&gus,NULL,NULL,0);
        gf1_pio_init(pio_extra,PIO_EXTRA,&gus);
        shared_mode=5;
        dma_mode=1;
        return 1;
    }
    irq_code=probe_alloc(&coex_code_sel);
    if (!irq_code ||
        !gf1_guest_init(&gus,1,no_claim,NULL,sample_ram,sizeof(sample_ram)) ||
        (coex_pm_auto && !PTRAP_AddRange(0x240,0x801,ports)) ||
        !PTRAP_AddRange(0x33e,0x2f1,pio_reg_ports))
        return 0;
    memcpy(NearPtr(irq_code),gus_blob,sizeof(gus_blob));
    gf1_register_engine_init(&dma.gf1,&gus,shared_dma_byte,NULL,3);
    if (coex_pm_auto) gf1_pio_init(pio_extra,PIO_EXTRA,&gus);
    FerricGus_SharedDMA_Enable();
    shared_mode=5;
    dma_mode=1;
    return 1;
}

static int gus_coex_timer_start(void)
{
    __dpmi_raddr v;
    if (probe_timer_vector_get(&coex_old_timer) || !coex_old_timer.v86.segment) return 0;
    memcpy(NearPtr(irq_code+blob_word(8)),&coex_old_timer,4);
    resident_sleep=NearPtr(irq_code+blob_word(14));
    *resident_sleep=1;
    v.v86.segment=(uint16_t)(irq_code>>4);
    v.v86.offset=(uint16_t)blob_word(6);
    coex_timer_live=!probe_timer_vector_set(&v);
    return coex_timer_live;
}

static void gus_coex_restore(void)
{
    if (resident_sleep) *resident_sleep=1;
    if (coex_timer_live && probe_timer_vector_set(&coex_old_timer)) for (;;) {}
    if (coex_code_sel>=0) __dpmi_free_dos_memory(coex_code_sel);
}

static void dma_pair(unsigned port,unsigned value)
{
    out_byte(port,value&255);
    out_byte(port,value>>8);
}

static int shared_fixture(void)
{
    int16_t pcm[8]={100,200,300,400,500,600,700,800};
    /* Exact VSBHDA DMA1/5 register handlers; stock control uses no GF1. */
    out_byte(0x0c,0);
    dma_pair(2,0x1122); dma_pair(3,7); out_byte(0x83,1);
    out_byte(0x0b,0x49); out_byte(0x0a,1);
    if (VDMA_GetBase(1)!=0x11122 || VDMA_GetCount(1)!=8 ||
        VDMA_UpdatePos(1,2)!=2) return 0;
    if (shared_mode==6) return VDMA_GetPos(1)==2 && VDMA_GetCount(1)==6;
    out_byte(0x0a,7);
    out_byte(0x0c,0);
    dma_pair(6,source&0xffff); dma_pair(7,2); out_byte(0x82,source>>16);
    out_byte(0x0b,0x4b); out_byte(0x0a,3);
    if (VDMA_GetBase(3)!=source || VDMA_GetCount(3)!=3 ||
        VDMA_GetBase(1)!=0x11122 || VDMA_GetCount(1)!=6) return 0;
    gf1_register_engine_init(&dma.gf1,&gus,shared_dma_byte,NULL,3);
    probe_reg(0x4c,0x700);
    probe_reg(0x4c,0x700);
    probe_reg(0x42,0x20);
    probe_reg(0x41,0x2100);
    if (gf1_register_pump(&dma.gf1,1)!=1 || VDMA_UpdatePos(1,1)!=3 ||
        gf1_register_pump(&dma.gf1,2)!=2 || VDMA_GetPos(3)!=3 ||
        VDMA_GetPos(1)!=3 || VDMA_GetCount(1)!=5) return 0;
    out_byte(0x343,0x41);
    if ((in_word(0x344)&0x4000)!=0x4000 || (in_word(0x344)&0x4000)) return 0;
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
    if (dma_ports_done!=9) return 0;
    if (irq_mode) {
        if (!guest_timer_irq()) return 0;
    } else if (gf1_dma3_pump(&dma,3)!=3 ||
               !gf1_dma3_take_irq(&dma,0,1) || !guest_irq_read_terminal() ||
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

static uint32_t probe_ind(unsigned);
#pragma aux probe_ind = "in eax,dx" parm [edx] value [eax] modify exact [eax]
static void probe_outd(unsigned, uint32_t);
#pragma aux probe_outd = "out dx,eax" parm [edx] [eax] modify exact []

void ferric_gus_card_probe(const char *stage, unsigned reason)
{
    printf("GUSWAV backend %s reason %x\n",stage,reason);
}

static uint16_t backend_bm;

static void observe_backend_pci(void)
{
    __dpmi_regs r;
    uint32_t saved=probe_ind(0xcf8);
    unsigned devfn;
    memset(&r,0,sizeof(r));
    r.x.ax=0xb101;
    r.x.flags=0x203;
    r.x.ss=(uint16_t)(_linear_rmstack>>4);
    r.x.sp=0x400;
    __dpmi_simulate_real_mode_interrupt(0x1a,&r);
    printf("GUSWAV PCI BIOS: AX=%x FLAGS=%x SIG=%x\n",
           r.x.ax,r.x.flags,(unsigned)r.d.edx);
    for (devfn=0; devfn<256; ++devfn) {
        uint32_t base=UINT32_C(0x80000000)|((uint32_t)devfn<<8);
        uint32_t id, cls, a, b;
        probe_outd(0xcf8,base);
        id=probe_ind(0xcfc);
        if ((id & 0xffff)==0xffff) continue;
        probe_outd(0xcf8,base|8); cls=probe_ind(0xcfc);
        if ((cls>>24)!=4) continue;
        probe_outd(0xcf8,base|0x10); a=probe_ind(0xcfc);
        probe_outd(0xcf8,base|0x14); b=probe_ind(0xcfc);
        if (id==UINT32_C(0x24158086) && (b&1)) backend_bm=(uint16_t)(b&0xfffc);
        printf("GUSWAV PCI multimedia: %x ID=%x CLASS=%x BAR0=%x BAR1=%x\n",
               devfn,(unsigned)id,(unsigned)cls,(unsigned)a,(unsigned)b);
    }
    probe_outd(0xcf8,saved);
}

static void observe_ring(const char *stage)
{
    unsigned b=backend_bm;
    if (b) printf("GUSWAV %s CIV=%x LVI=%x SR=%x PICB=%x CR=%x BDBAR=%x\n",
                  stage,in_byte(b+0x14),in_byte(b+0x15),in_word(b+0x16),
                  in_word(b+0x18),in_byte(b+0x1b),(unsigned)probe_ind(b+0x10));
}

static void capture_backend(void *ctx, int16_t *pcm, unsigned samples)
{
    AU_writedata(ctx,pcm,samples);
}

/* This writer is entered only by the opt-in QEMU fixture. It does not
 * install a hardware ISR; it services the normal VSBHDA ring in foreground. */
static int play_to_backend(void)
{
    void *au;
    volatile const uint32_t *bios_ticks=NearPtr(0x46c);
    uint32_t start, loops=0, frames=0;
    int16_t pcm[256];
    int ok=0;
    gvars.freq=48000;
    /* Give foreground polls enough lead time; keep AU's default safety gap. */
    gvars.buffers=16;
    gvars.period_size=512;
    observe_backend_pci();
    au=AU_init(&gvars);
    if (!au) {
        printf("GUSPROBE: backend missing (rate %d)\n",gvars.freq);
        return 0;
    }
    if (AU_setrate(au,48000,2,16)!=48000) goto close;
    AU_setmixer_init(au);
    AU_setmixer_outs(au,MIXER_SETMODE_ABSOLUTE,70);
    /* Repeat the three DMA-loaded samples at 500 Hz. At 48k output,
     * 0x20 selects 32 output frames per source byte in this test slice. */
    probe_reg(0x01,0x20);
    probe_reg(0x00,0x0800); /* GF1 wave control lives in the high byte. */
    if (!dma.gf1.sample.playing || !dma.gf1.sample.loop) goto close;
    observe_ring("prepared");
    AU_start(au);
    observe_ring("started");
    start=*bios_ticks;
    while ((uint32_t)(*bios_ticks-start)<12 && ++loops<5000000UL) {
        if (AU_cardbuf_space(au)<sizeof(pcm)) continue;
        memset(pcm,0,sizeof(pcm));
        FerricGUS_OutputMix(pcm,128,capture_backend,au);
        frames+=128;
    }
    observe_ring("before stop");
    AU_stop(au);
    printf("GUSPROBE: backend %s submitted %u frames\n",
           AU_getshortname(au),(unsigned)frames);
    ok=frames>=4800;
close:
    AU_close(au);
    return ok;
}

static int ferric_gus_rehearse(int rm, int dma_request)
{
    int stack_sel=-1, code_sel=-1, source_sel=-1, active=0, stage=1;
    uint32_t lin;
    __dpmi_regs r;
    _linear_psp = _get_linear_psp();
    __djgpp_stack_top = _get_stack_top();
    dwDS = probe_stack_selector();
    if (!dwDS || !__djgpp_stack_top) goto done;
    _linear_rmstack = probe_alloc(&stack_sel);
    if (dma_request>=5) {
        shared_mode=dma_request;
        if (shared_mode==5) {
            source=probe_alloc(&source_sel);
            if (!source || (source&0xffff)>0xfffd ||
                !gf1_guest_init(&gus,1,no_claim,NULL,sample_ram,sizeof(sample_ram)) ||
                !PTRAP_AddRange(0x342,0x2f,ports)) goto done;
            memcpy(NearPtr(source),"\x20\xe0\x7f",3);
            dma_mode=1;
            FerricGus_SharedDMA_Enable();
        }
        VDMA_PortTrap(1,5); /* sole owner of shared 8237 ports in this lane */
        if (!PTRAP_DetectHDPMI()) goto done;
        stage=3;
        active=1;
        /* VDMA forwards shared control bytes exactly like stock VSBHDA.
         * Use HDPMI's untrapped passthrough rather than recursing on OUT. */
        UntrappedIO_OUT_Handler=&PTRAP_UntrappedIO_OUT;
        UntrappedIO_IN_Handler=&PTRAP_UntrappedIO_IN;
        if (!PTRAP_Install_PortTraps(0,1)) goto done;
        stage=4;
        if (!shared_fixture()) goto done;
        if (shared_mode==5 && !play_to_backend()) { stage=6; goto done; }
        stage=0;
        goto done;
    }
    if (!_linear_rmstack || !gf1_guest_init(&gus,1,no_claim,NULL,sample_ram,sizeof(sample_ram)) ||
        !PTRAP_AddRange(0x342,0x2f,ports)) goto done;
    if (dma_request) {
        source=probe_alloc(&source_sel);
        irq_code=probe_alloc(&code_sel);
        if (!irq_code) goto done;
        memcpy(NearPtr(irq_code),gus_blob,sizeof(gus_blob));
        if (!source || (source & 0xffff)>0xfffd ||
            !PTRAP_AddRange(0x06,3,ports) || !PTRAP_AddRange(0x0a,7,ports) ||
            !PTRAP_AddRange(0x82,1,ports)) goto done;
        memcpy(NearPtr(source),"\x20\xe0\x7f",3);
        gf1_dma3_init(&dma,&gus,guest_byte,NULL);
        dma_mode=1;
        irq_mode=dma_request>=3;
        resident_mode=dma_request==4;
        if (irq_mode && !PTRAP_AddRange(resident_mode?0x33a:0x33e,resident_mode?0x1f:1,ports))
            goto done;
    }
    stage=2;
    if (!rm && !PTRAP_DetectHDPMI()) goto done;
    if ((rm || dma_mode) && (PTRAP_GetQEMMVersion() < 0x703 || !PTRAP_Init_RM()))
        goto done;
    stage=3;
    active=1;
    if (!PTRAP_Install_PortTraps(rm || dma_mode,!rm)) goto done;
    stage=4;
    if (resident_mode) {
        __dpmi_raddr old_timer, v;
        if (probe_timer_vector_get(&old_timer) || !old_timer.v86.segment) goto done;
        memcpy(NearPtr(irq_code+blob_word(8)),&old_timer,4);
        v.v86.segment=(uint16_t)(irq_code>>4);
        v.v86.offset=(uint16_t)blob_word(6);
        resident_sleep=NearPtr(irq_code+blob_word(14));
        *resident_sleep=1;
        if (probe_timer_vector_set(&v)) goto done;
        printf("GUSPROBE: %s\n","resident V86 IRQ7 test installed");
        return 0; /* Scratch VM owns DOS allocations and traps until power-off. */
    }
    if (dma_mode) {
        if (!play_dma3_fixture()) goto done;
        if (dma_request==2 && !play_to_backend()) { stage=6; goto done; }
    } else if (rm) {
        lin=probe_alloc(&code_sel);
        if (!lin) goto done;
        memcpy(NearPtr(lin),gus_blob,sizeof(gus_blob));
        memset(&r,0,sizeof(r));
        r.x.cs=(uint16_t)(lin>>4);
        r.x.ip=(uint16_t)blob_word(0);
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
    if (active && !PTRAP_Uninstall_PortTraps(!shared_mode && (rm || dma_mode),!rm)) {
        puts("GUSPROBE: trap restore failed");
        for (;;) {}
    }
    if (source_sel>=0 && __dpmi_free_dos_memory(source_sel)) stage=5;
    if (code_sel>=0 && __dpmi_free_dos_memory(code_sel)) stage=5;
    if (stack_sel>=0 && __dpmi_free_dos_memory(stack_sel)) stage=5;
    if (stage) printf("GUSPROBE: %s stage=%d words=%u FAIL\n",
                     rm?"QPI":"HDPMI",stage,rm?rm_words:pm_words);
    else printf("GUSPROBE: %s PASS\n",shared_mode==6?"stock SB VDMA control":shared_mode==5?"shared SB DMA1 and GF1 DMA3 with WAV submission":dma_request==2?"GUS backend WAV submission":irq_mode?"timer-driven guest IRQ7 with virtual EOI":dma_mode?"HDPMI DMA3 and V86 IRQ7 through PCM seam":rm?"QPI word":"HDPMI word");
    return stage!=0;
}
