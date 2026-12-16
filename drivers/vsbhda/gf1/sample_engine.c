/* SPDX-License-Identifier: GPL-2.0-only */
#include "sample_engine.h"
#include <string.h>

void gf1_sample_init(struct gf1_sample_engine *s, struct gf1 *dev)
{
    memset(s,0,sizeof(*s));
    s->dev=dev;
    gf1_sample_direct_gain(s,0xfff0);
}

int gf1_upload_begin(struct gf1_sample_engine *s, uint32_t dest, uint32_t bytes)
{
    if (!s->dev || !s->dev->ram || !(s->dev->reset & 1) ||
        s->active || s->complete || s->playing || !bytes ||
        dest>=GF1_RAM_BYTES || bytes>GF1_RAM_BYTES-dest)
        return 0;
    s->dest=dest;
    s->bytes=bytes;
    s->copied=0;
    s->active=1;
    return 1;
}

unsigned gf1_upload_pump(struct gf1_sample_engine *s, unsigned budget,
                         gf1_dma_read_byte source, void *context)
{
    unsigned n=0;
    uint8_t byte;
    if (!s->active || !source) return 0;
    if (!(s->dev->reset & 1)) { s->active=0; return 0; }
    if (budget>GF1_UPLOAD_SLICE) budget=GF1_UPLOAD_SLICE;
    while (n<budget && s->copied<s->bytes && source(context,s->copied,&byte)) {
        s->dev->ram[s->dest+s->copied++]=byte;
        ++n;
    }
    if (s->copied==s->bytes) { s->active=0; s->complete=1; }
    return n;
}

int gf1_upload_take_complete(struct gf1_sample_engine *s)
{
    int result=s->complete;
    s->complete=0;
    return result;
}

int gf1_sample_start(struct gf1_sample_engine *s, uint32_t first, uint32_t end,
                     uint32_t step, unsigned pan, int loop)
{
    if (!s->dev || !s->dev->ram || (s->dev->reset & 3)!=3 || s->active ||
        first>=end || end>GF1_RAM_BYTES || !step || pan>15)
        return 0;
    s->first=s->cursor=first;
    s->end=end;
    s->step=step;
    s->fraction=0;
    s->pan=(uint8_t)pan;
    s->playing=1;
    s->loop=(uint8_t)!!loop;
    return 1;
}

static void logarithmic_gain(struct gf1_sample_engine *s)
{
    /* GF1 exponent/mantissa model normalized to unity at FFFh.
     * QEMU ae35f033b874 hw/audio/gusemu_mixer.c carries 5 fractional bits. */
    uint32_t log_volume=s->volume32>>9;
    uint32_t mantissa=UINT32_C(256)+(log_volume&255);
    s->gain_q16=((mantissa<<(log_volume>>8))*2)/511;
}

void gf1_sample_direct_gain(struct gf1_sample_engine *s, uint16_t value)
{
    s->volume32=(uint32_t)(value&0xfff0u)<<5;
    logarithmic_gain(s);
}

void gf1_sample_ramp(struct gf1_sample_engine *s, uint8_t first, uint8_t last,
                     uint8_t rate, unsigned voices, int reverse)
{
    uint32_t delta;
    s->ramp_delta=0;
    if (first>last || voices<14 || voices>32) return;
    /* QEMU GF1 rate/increment equation at the existing 48 kHz sink. */
    delta=(UINT32_C(512)*(rate&63))>>((rate>>6)*3);
    delta=((delta*UINT32_C(22050)/48000)*14)/voices;
    s->ramp_target=(uint32_t)(reverse ? first : last)<<13;
    s->ramp_delta=reverse ? -(int32_t)delta : (int32_t)delta;
}

static void advance_ramp(struct gf1_sample_engine *s)
{
    int32_t next;
    if (!s->ramp_delta) return;
    next=(int32_t)s->volume32+s->ramp_delta;
    if ((s->ramp_delta<0 && next<=(int32_t)s->ramp_target) ||
        (s->ramp_delta>0 && next>=(int32_t)s->ramp_target)) {
        next=(int32_t)s->ramp_target;
        s->ramp_delta=0;
    }
    s->volume32=(uint32_t)next;
    logarithmic_gain(s);
}

static int16_t clip(int32_t value)
{
    return (int16_t)(value>32767 ? 32767 : value< -32768L ? -32768L : value);
}

unsigned gf1_sample_mix(struct gf1_sample_engine *s, int16_t *pcm, unsigned frames)
{
    unsigned n=0;
    if (!s->playing || !pcm) return 0;
    if ((s->dev->reset & 3)!=3) { s->playing=0; return 0; }
    if (frames>GF1_RENDER_SLICE) frames=GF1_RENDER_SLICE;
    while (n<frames && s->playing) {
        unsigned byte=s->dev->ram[s->cursor];
        int32_t sample=(byte>=128 ? (int32_t)byte-256 : (int32_t)byte)*256;
        unsigned i=n++*2;
        uint32_t fraction=s->fraction+(s->step & UINT32_C(0xffff));
        if (s->gain_q16!=UINT32_C(65536))
            sample=(sample*(int32_t)s->gain_q16)/INT32_C(65536);
        pcm[i]=clip((int32_t)pcm[i]+sample*(15-s->pan)/15);
        pcm[i+1]=clip((int32_t)pcm[i+1]+sample*s->pan/15);
        advance_ramp(s);
        s->fraction=fraction & UINT32_C(0xffff);
        s->cursor+=(s->step>>16)+(fraction>>16);
        if (s->cursor>=s->end) {
            if (!s->loop) s->playing=0;
            else s->cursor=s->first+(s->cursor-s->first)%(s->end-s->first);
        }
    }
    return n;
}
