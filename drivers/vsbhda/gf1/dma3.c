/* SPDX-License-Identifier: GPL-2.0-only */
#include "dma3.h"
#include <string.h>

static int transfer_byte(void *ctx, uint32_t offset, uint8_t *v)
{
    struct gf1_dma3 *d=ctx;
    (void)offset;
    if (d->masked || !d->remaining || !d->read_memory ||
        !d->read_memory(d->memory, ((uint32_t)d->page<<16)|d->address,v))
        return 0;
    ++d->address; /* low 16-bit wrap, page is not incremented by the 8237 */
    --d->count;
    --d->remaining;
    return 1;
}

void gf1_dma3_init(struct gf1_dma3 *d, struct gf1_guest *g, gf1_guest_read read, void *mem)
{
    memset(d,0,sizeof(*d));
    d->read_memory=read;
    d->memory=mem;
    d->masked=1;
    gf1_register_engine_init(&d->gf1,g,transfer_byte,d,0);
}

int gf1_dma3_port(struct gf1_dma3 *d, unsigned port, int write, uint8_t *v)
{
    uint16_t *word;
    unsigned bit;
    int active=d->gf1.sample.active;
    if (!v) return 0;
    switch (port) {
    case 0x06: case 0x07:
        word=port==0x06 ? &d->address : &d->count;
        bit=port==0x06 ? 1u : 4u;
        if (write && !active) {
            d->seen |= (uint8_t)(d->upper?bit<<1:bit);
            if (d->upper) *word=(uint16_t)((*word & 0xffu)|((uint16_t)*v<<8));
            else *word=(uint16_t)((*word & 0xff00u)|*v);
        } else if (!write) *v=(uint8_t)(d->upper?*word>>8:*word);
        d->upper ^= 1;
        return 1;
    case 0x82:
        if (write && !active) { d->page=*v; d->seen |= 0x10; }
        else if (!write) *v=d->page;
        return 1;
    case 0x0a:
        if (!write || (*v&3)!=GF1_DMA_CHANNEL) return 0;
        d->masked=(uint8_t)!!(*v&4);
        return 1;
    case 0x0b:
        if (!write || (*v&3)!=GF1_DMA_CHANNEL) return 0;
        if (!active) { d->mode=*v; d->seen |= 0x20; }
        return 1;
    case 0x0c:
        if (!write) return 0;
        d->upper=0;
        return 1;
    default:
        return 0;
    }
}

int gf1_dma3_gf1(struct gf1_dma3 *d, unsigned port, unsigned width, int write, uint16_t *v)
{
    int before=d->gf1.sample.active;
    int terminal=d->gf1.terminal;
    /* Count is N-1. Only single-transfer, incrementing memory-to-device
     * mode (4Bh); reject other modes rather than silently adapting them. */
    if (!before)
        d->gf1.count=(d->seen==0x3f && d->mode==0x4b) ? (uint32_t)d->count+1 : 0;
    if (!gf1_register_access(&d->gf1,port,width,write,v)) return 0;
    if (!before && d->gf1.sample.active) d->remaining=d->gf1.count;
    if (before && !d->gf1.sample.active) d->remaining=0;
    if (terminal && !d->gf1.terminal) d->irq_delivered=0;
    return 1;
}

unsigned gf1_dma3_pump(struct gf1_dma3 *d, unsigned budget)
{
    unsigned done=gf1_register_pump(&d->gf1,budget);
    if (done && !d->remaining) d->seen &= (uint8_t)~0x0cu;
    return done;
}

int gf1_dma3_take_irq(struct gf1_dma3 *d, uint8_t master_mask, int enabled)
{
    if (!enabled || (master_mask & 0x80) || !d->gf1.terminal ||
        d->irq_in_service || d->irq_delivered) return 0;
    d->irq_in_service=d->irq_delivered=1;
    return 1;
}

int gf1_dma3_eoi(struct gf1_dma3 *d, unsigned irq)
{
    if (irq!=GF1_VIRTUAL_IRQ || !d->irq_in_service) return 0;
    d->irq_in_service=0;
    return 1;
}
