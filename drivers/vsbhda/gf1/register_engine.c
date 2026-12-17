/* SPDX-License-Identifier: GPL-2.0-only */
#include "register_engine.h"
#include <string.h>

void gf1_register_engine_init(struct gf1_register_engine *e, struct gf1_guest *g,
                              gf1_dma_read_byte read_byte, void *source,
                              uint32_t source_bytes)
{
    memset(e,0,sizeof(*e));
    e->guest=g;
    e->read_byte=read_byte;
    e->source=source;
    e->count=source_bytes;
    e->wave_control=3;
    gf1_sample_init(&e->sample,&g->core);
    gf1_sample_direct_gain(&e->sample,0);
}

static uint32_t high(uint32_t old, uint16_t value)
{
    return (old & UINT32_C(0xffff)) | ((uint32_t)(value & 0x1fff)<<16);
}
static uint32_t low(uint32_t old, uint16_t value)
{
    return (old & UINT32_C(0x1fff0000)) | value;
}

static uint32_t output_step(const struct gf1_register_engine *e)
{
    uint32_t freq=e->frequency>>1;
    /* A programmed voice count sets the native GF1 DAC cadence
     * (44.1 kHz at 14 voices); the disposable sink renders at 48 kHz.
     * 617400*128/48000 simplifies to 8232/5 without a wide multiply.
     * Unprogrammed fixture cadence remains unchanged. */
    return e->active_voices ? freq*UINT32_C(8232)/(5u*e->active_voices) : freq<<7;
}

void gf1_register_set_voice_count(struct gf1_register_engine *e, unsigned count)
{
    e->active_voices=(uint8_t)count;
    if (e->sample.playing) e->sample.step=output_step(e);
}

static void commit(struct gf1_register_engine *e)
{
    struct gf1 *g=&e->guest->core;
    uint16_t v=g->data;
    uint8_t hi=(uint8_t)(v>>8);
    if (g->selected==GF1_RESET && !(hi & 1)) {
        gf1_register_engine_init(e,e->guest,e->read_byte,e->source,e->count);
        return;
    }
    switch (g->selected) {
    case 0x0e: {
        unsigned count=(hi&31)+1;
        gf1_register_set_voice_count(e,count<14 ? 14 : count);
        return;
    }
    case 0x41:
        if (!(hi & 1)) {
            e->sample.active=0;
            e->dma_control=0;
        } else if (!e->read_byte || (hi & ~0x21u) || e->terminal ||
                   !gf1_upload_begin(&e->sample,(uint32_t)e->dma_address<<4,e->count)) {
            if (!e->sample.active) e->dma_control=0;
        } else e->dma_control=hi;
        return;
    case 0x42:
        if (!e->sample.active) e->dma_address=v;
        return;
    default:
        break;
    }
    if (g->voice!=e->voice_index) return;
    switch (g->selected) {
    case 0x00:
        e->wave_control=3;
        if ((hi & ~8u) ||
            (e->first & 511) || (e->end & 511) ||
            e->current!=e->first ||
            !gf1_sample_start(&e->sample,e->first>>9,e->end>>9,
                              output_step(e),e->pan,hi & 8)) {
            e->sample.playing=0;
        } else {
            e->wave_control=hi;
        }
        break;
    case 0x01: e->frequency=v; break;
    case 0x02: e->first=high(e->first,v); break;
    case 0x03: e->first=low(e->first,v); break;
    case 0x04: e->end=high(e->end,v); break;
    case 0x05: e->end=low(e->end,v); break;
    case 0x06: e->ramp_rate=hi; break;
    case 0x07: e->ramp_first=hi; break;
    case 0x08: e->ramp_last=hi; break;
    case 0x09:
        e->volume=v & 0xfff0u;
        gf1_sample_direct_gain(&e->sample,e->volume);
        break;
    case 0x0a: e->current=high(e->current,v); break;
    case 0x0b: e->current=low(e->current,v); break;
    case 0x0c: e->pan=hi & 15; break;
    case 0x0d:
        if (hi & ~0x40u) e->sample.ramp_delta=0;
        else gf1_sample_ramp(&e->sample,e->ramp_first,e->ramp_last,e->ramp_rate,
                             e->active_voices ? e->active_voices : 14,hi & 0x40);
        break;
    }
}

int gf1_register_access(struct gf1_register_engine *e, unsigned port,
                        unsigned width, int write, uint16_t *value)
{
    struct gf1 *g=&e->guest->core;
    uint16_t report;
    int data=port==0x344 || port==0x345;
    if (!gf1_guest_access(e->guest,port,width,write,value)) return 0;
    if (write) {
        if (port==0x345 || (port==0x344 && width==2)) commit(e);
        return 1;
    }
    if (!data) return 1;
    if (g->selected==0x41) {
        report=(uint16_t)((e->dma_control | (e->terminal?0x40:0))<<8);
        if (port==0x345 || width==2) e->terminal=0;
    } else if (g->selected==0x42) report=e->dma_address;
    else if (g->selected==0x80 && g->voice==e->voice_index)
        report=(uint16_t)((e->sample.playing?e->wave_control:3u)<<8);
    else return 1;
    if (width==1) report=port==0x345 ? report>>8 : report & 0xffu;
    g->latch=(uint8_t)report;
    *value=report;
    return 1;
}

unsigned gf1_register_pump(struct gf1_register_engine *e, unsigned budget)
{
    unsigned n=gf1_upload_pump(&e->sample,budget,e->read_byte,e->source);
    if (gf1_upload_take_complete(&e->sample)) {
        e->terminal=(uint8_t)!!(e->dma_control & 0x20);
        e->dma_control &= (uint8_t)~1u;
    }
    return n;
}

/* Bounded PIO bank: per-slot playback registers and shared DRAM, global
 * controls and DMA on the primary only. Extra entries never own DMA. */
void gf1_pio_init(struct gf1_register_engine *extra, unsigned count,
                  struct gf1_guest *g)
{
    unsigned i;
    if (count>GF1_PIO_MAX_EXTRA) return;
    for (i=0;i<count;++i) {
        gf1_register_engine_init(&extra[i],g,NULL,NULL,0);
        extra[i].voice_index=(uint8_t)(i+1);
    }
}

int gf1_pio_access(struct gf1_register_engine *primary,
                   struct gf1_register_engine *extra, unsigned count,
                   unsigned port, unsigned width, int write, uint16_t *value)
{
    struct gf1 *g=&primary->guest->core;
    unsigned reg=g->selected, slot=g->voice, i;
    int data=port==0x344 || port==0x345;
    struct gf1_register_engine *target=primary;
    if (count>GF1_PIO_MAX_EXTRA) return 0;
    if (data && slot && slot<=count && (reg<=0x0d || reg==0x80))
        target=&extra[slot-1];
    if (!gf1_register_access(target,port,width,write,value))
        return 0;
    if (data && write && (port==0x345 || width==2)) {
        unsigned hi=port==0x345 ? *value&255 : *value>>8;
        if (reg==GF1_RESET && !(hi&1)) gf1_pio_init(extra,count,primary->guest);
        if (reg==0x0e)
            for (i=0;i<count;++i)
                gf1_register_set_voice_count(&extra[i],primary->active_voices);
    }
    return 1;
}

unsigned gf1_pio_mix(struct gf1_register_engine *primary,
                     struct gf1_register_engine *extra, unsigned count,
                     int16_t *pcm, unsigned frames)
{
    unsigned i,n;
    if (count>GF1_PIO_MAX_EXTRA) return 0;
    n=gf1_sample_mix(&primary->sample,pcm,frames);
    /* Hardware scans only the programmed DAC voices. Without a count use
     * the 14-voice minimum for slot admission, but keep fixture pitch. */
    if (count>=(primary->active_voices ? primary->active_voices : 14))
        count=(primary->active_voices ? primary->active_voices : 14)-1;
    for (i=0;i<count;++i) {
        unsigned mixed;
        if (!extra[i].sample.playing) continue;
        mixed=gf1_sample_mix(&extra[i].sample,pcm,frames);
        if (mixed>n) n=mixed;
    }
    return n;
}

void gf1_pio_voice1_init(struct gf1_register_engine *extra, struct gf1_guest *g)
{
    gf1_pio_init(extra,1,g);
}

int gf1_pio_pair_access(struct gf1_register_engine *primary,
                        struct gf1_register_engine *extra, unsigned port,
                        unsigned width, int write, uint16_t *value)
{
    return gf1_pio_access(primary,extra,1,port,width,write,value);
}

unsigned gf1_pio_pair_mix(struct gf1_register_engine *primary,
                          struct gf1_register_engine *extra,
                          int16_t *pcm, unsigned frames)
{
    return gf1_pio_mix(primary,extra,1,pcm,frames);
}
