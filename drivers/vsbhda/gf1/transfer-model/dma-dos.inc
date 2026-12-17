/* SPDX-License-Identifier: GPL-2.0-only */
/* Disposable FreeDOS fixture, included exclusively in GUSXFER.EXE. */
#include "gf1/gf1_transfer.h"
#include "gf1/xfer-timer-blob.h"

extern unsigned FerricGus_XferFlip(void);
extern unsigned FerricGus_XferMode(void);
extern unsigned FerricGus_XferTC(void);
enum { XFER_MANUAL=1, XFER_AUTO, XFER_NEGATIVE, XFER_IRQ };
static unsigned xfer_review, xfer_written, xfer_services;
static uint32_t xfer_last_tick;
static __dpmi_raddr xfer_previous_tick;
static int xfer_tick_sel=-1;
static unsigned xfer_timer_live, xfer_servicing;
static uint32_t xfer_original_irq7, xfer_irq_epoch;
static unsigned xfer_irq_mask=1, xfer_irq_inflight, xfer_irq_acked;
static int xfer_eoi(uint16_t port, uint8_t cmd)
{
    if (xfer_review!=XFER_IRQ || !xfer_irq_inflight || port!=0x20 ||
        cmd!=0x67 || VIRQ_Irq!=-1)
        return 0;
    if (xfer_tx.state!=GF1T_DONE) {
        xfer_irq_inflight=0;
        ++xfer_irq_acked;
        PTRAP_SetPICPortTrap(0);
    }
    return 1;  /* Specific virtual IRQ7 EOI never reaches the physical PIC. */
}
static uint32_t xfer_base, xfer_epoch;
static uint16_t xfer_dst;
static uint8_t xfer_control;
static int xfer_selector=-1;
static struct gf1t_transfer xfer_tx;

static uint32_t xfer_alloc(int *);
#pragma aux xfer_alloc = \
    "mov bx,0800h" "mov ax,0100h" "int 31h" "jnc short xfer_alloc_ok" \
    "xor eax,eax" "jmp short xfer_alloc_end" \
    "xfer_alloc_ok:" "movzx edx,dx" "mov [esi],edx" "movzx eax,ax" "shl eax,4" \
    "xfer_alloc_end:" \
    parm [esi] value [eax] modify exact [eax ebx edx]

static bool xfer_read(void *unused, uint32_t offset, uint8_t *byte)
{
    uint32_t base=VDMA_GetBase(3), pos=VDMA_GetPos(3);
    (void)unused;
    if (offset>=0x4000 || base<xfer_base || base-xfer_base>=0x4000 ||
        pos>=0x4000-(base-xfer_base) || offset!=base-xfer_base+pos ||
        VDMA_GetCount(3)<=0 || VDMA_IsMasked(3))
        return false;
    *byte=*(const uint8_t *)NearPtr(xfer_base+offset);
    VDMA_UpdatePos(3,1);
    return true;
}

static int xfer_prepare(void)
{
    struct gf1t_fixture fixture;
    uint32_t base=xfer_alloc(&xfer_selector);
    if (base<GF1T_WINDOW_MIN || base>GF1T_WINDOW_END-0x8000)
        return 0;
    xfer_base=(base+0x3fff)&~UINT32_C(0x3fff); /* aligned within own allocation */
    fixture.window_base=xfer_base;
    fixture.window_bytes=0x4000;
    fixture.dram=sample_ram;
    fixture.dram_bytes=sizeof sample_ram;
    fixture.read=xfer_read;
    fixture.context=NULL;
    if (!gf1t_init(&xfer_tx,fixture)) return 0;
    FerricGus_SharedDMA_Enable();
    return 1;
}
static int xfer_timer_start(void)
{
    __dpmi_raddr v;
    uint32_t code;
    unsigned entry=xfer_timer_blob[0] | ((unsigned)xfer_timer_blob[1]<<8);
    unsigned old_ptr=xfer_timer_blob[2] | ((unsigned)xfer_timer_blob[3]<<8);
    if (xfer_review!=XFER_AUTO && xfer_review!=XFER_IRQ) return 1;
    xfer_original_irq7=*(volatile const uint32_t *)NearPtr(0x3c);
    if (probe_timer_vector_get(&xfer_previous_tick) ||
        !xfer_previous_tick.v86.segment || entry>=sizeof xfer_timer_blob ||
        old_ptr>sizeof xfer_timer_blob-4)
        return 0;
    code=probe_alloc(&xfer_tick_sel);
    if (!code || code<GF1T_WINDOW_MIN ||
        code>GF1T_WINDOW_END-0x400)
        return 0;
    memcpy(NearPtr(code),xfer_timer_blob,sizeof xfer_timer_blob);
    memcpy(NearPtr(code+old_ptr),&xfer_previous_tick,4);
    v.v86.segment=(uint16_t)(code>>4);
    v.v86.offset=(uint16_t)entry;
    xfer_last_tick=*(volatile const uint32_t *)NearPtr(0x46c);
    if (probe_timer_vector_set(&v)) return 0;
    xfer_timer_live=1;
    return 1;
}
static void xfer_cleanup(void)
{
    if (xfer_timer_live) {
        if (probe_timer_vector_set(&xfer_previous_tick)) {
            puts("GUSXFER: timer restore failed; retain fixture");
            for (;;) {}
        }
        xfer_timer_live=0;
    }
    if (xfer_tick_sel>=0) {
        __dpmi_free_dos_memory(xfer_tick_sel);
        xfer_tick_sel=-1;
    }
    if (xfer_selector>=0) {
        __dpmi_free_dos_memory(xfer_selector);
        xfer_selector=-1;
        xfer_base=0;
    }
}

static int xfer_transport(unsigned rm, uint16_t port, unsigned width,
                           int write, uint32_t *value)
{
    unsigned reg= gus.core.selected;
    unsigned high= width==2 ? (*value>>8)&255u : *value&255u;
    unsigned committed= (width==1 && port==0x345) || (width==2 && port==0x344);
    unsigned relevant = (port==0x344 && width==2) || (port==0x345 && width==1);
    if (xfer_review==XFER_IRQ && rm && width==1 && port==0x21) {
        unsigned physical=UntrappedIO_IN(0x21);
        if (write) {
            /* Sole test scope: change only our virtual bit; never write the PIC. */
            if (((physical^*value)&0x7f)==0)
                xfer_irq_mask=(*value>>7)&1u;
        } else *value=(*value&~UINT32_C(255))|(physical&0x7f)|(xfer_irq_mask<<7);
        return 1;
    }
    /* Watch before stock VDMA mutates its shared flip-flop and DMA3 slot.
     * Only the stock trap handles those ports. Never hook IRQ7 or PIC. */
    if (width==1 && write) {
        if (port==6 || port==7) {
            unsigned bit=port==6 ? 1u : 2u;
            ++xfer_epoch;
            if (FerricGus_XferFlip()) xfer_written|=bit;
            else xfer_written&=~bit;
        } else if (port==0x82 || (port==0x0b && (*value&3)==3)) {
            ++xfer_epoch;
            xfer_written |= port==0x82 ? 4u : 8u;
        } else if (port==0x0d) {
            ++xfer_epoch;
            xfer_written=0;
        }
    }
    if (rm && width==1 && !write && port>=0x33a && port<=0x33d) {
        unsigned answer;
        if (port<0x33d)
            answer=(xfer_base>>((port-0x33a)*8))&255u;
        else {
            uint32_t now=*(volatile const uint32_t *)NearPtr(0x46c);
            if (!xfer_servicing && (xfer_review==XFER_MANUAL ||
                (xfer_timer_live && (xfer_review==XFER_AUTO || xfer_review==XFER_IRQ) && now!=xfer_last_tick))) {
                xfer_last_tick=now;
                xfer_servicing=1;
                if (gf1t_pump(&xfer_tx,xfer_epoch,VDMA_IsMasked(3)!=0,false,GF1T_SLICE))
                    ++xfer_services;
                xfer_servicing=0;
            }
            answer=xfer_tx.state==GF1T_ACTIVE ? 1 : xfer_tx.state==GF1T_DONE ? 2 : 0;
            if (xfer_review==XFER_IRQ && xfer_timer_live && !xfer_irq_mask &&
                !xfer_irq_inflight && VIRQ_Irq==-1 && answer==2 &&
                (xfer_control&0x20) && xfer_irq_epoch!=xfer_tx.generation) {
                uint32_t vector=*(volatile const uint32_t *)NearPtr(0x3c);
                if ((vector>>16) && vector!=xfer_original_irq7) {
                    xfer_irq_epoch=xfer_tx.generation;
                    xfer_irq_inflight=1;
                    PTRAP_SetPICPortTrap(1);
                    answer=0xa7;
                }
            }
        }
        *value=(*value&~UINT32_C(255))|answer;
        return 1;
    }
    /* Read-only slice receipt, independent of the private service gateway. */
    if (rm && width==1 && !write && port==0x33e && xfer_review!=XFER_MANUAL) {
        *value=(*value&~UINT32_C(255))|((xfer_review==XFER_IRQ ? xfer_irq_acked : xfer_services)&255u);
        return 1;
    }
    if (reg==GF1_RESET && write && committed && !(high&1)) {
        gf1t_pump(&xfer_tx,xfer_epoch,false,true,0);
        gf1t_take_tc(&xfer_tx,xfer_tx.generation);
        ++xfer_epoch;
        xfer_written=xfer_dst=xfer_control=0;
    }
    if ((reg==0x41 || reg==0x42) && (port==0x344 || port==0x345)) {
        uint16_t pair=(uint16_t)*value;
        if (!gf1_guest_access(&gus,port,width,write,&pair)) return 0;
        if (write && committed) {
            if (reg==0x42) {
                xfer_dst=gus.core.data;
                ++xfer_epoch;
            } else if (!(high&1)) {
                gf1t_pump(&xfer_tx,xfer_epoch,false,true,0);
                xfer_control=0;
            } else {
                uint32_t base=VDMA_GetBase(3);
                int32_t count=VDMA_GetCount(3);
                struct gf1t_program p;
                if (!(gus.core.reset&1) || VDMA_GetPos(3) || FerricGus_XferTC() ||
                    count<=0 || count>65536L)
                    return 1;
                p.generation=xfer_epoch;
                p.page=(uint8_t)(base>>16);
                p.address=(uint16_t)base;
                p.count_minus_one=(uint16_t)(count-1);
                p.dram_paragraph=xfer_dst;
                p.mode=(uint8_t)(FerricGus_XferMode()|3);
                p.control=(uint8_t)high;
                p.programmed=xfer_written==15;
                p.masked=VDMA_IsMasked(3)!=0;
                if (gf1t_begin(&xfer_tx,p)) {
                    xfer_control=(uint8_t)high;
                    xfer_written=0;
                }
            }
        }
        if (!write) {
            unsigned report=reg==0x42 ? xfer_dst : 0;
            uint32_t mask=width==2 ? 65535u : 255u;
            if (reg==0x41 && relevant) {
                unsigned tc=gf1t_take_tc(&xfer_tx,xfer_tx.generation);
                report=((xfer_control&~1u)|(xfer_tx.state==GF1T_ACTIVE ? 1u : 0u)|(tc ? 0x40u : 0))<<8;
            }
            if (width==1 && port==0x345) report>>=8;
            *value=(*value&~mask)|(report&mask);
        }
        return 1;
    }
    return 0;
}
