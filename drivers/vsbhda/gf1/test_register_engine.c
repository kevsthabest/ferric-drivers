/* SPDX-License-Identifier: GPL-2.0-only */
#include "register_engine.h"
#include <assert.h>
#include <stdio.h>

static uint8_t ram[GF1_RAM_BYTES];
static int free_port(void *c, unsigned p) { (void)c; (void)p; return 0; }
static int read_byte(void *c, uint32_t off, uint8_t *v)
{
    const uint8_t *data=c;
    if (off>=3) return 0;
    *v=data[off];
    return 1;
}
static void out(struct gf1_register_engine *e,unsigned p,unsigned w,uint16_t v)
{
    assert(gf1_register_access(e,p,w,1,&v));
}
static unsigned in(struct gf1_register_engine *e,unsigned p,unsigned w)
{
    uint16_t v=0;
    assert(gf1_register_access(e,p,w,0,&v));
    return v;
}
static void reg(struct gf1_register_engine *e,unsigned r,uint16_t v)
{
    out(e,0x343,1,(uint16_t)r);
    out(e,0x344,2,v);
}

static void pio_out(struct gf1_register_engine *e,struct gf1_register_engine *extra,
                    unsigned count,unsigned p,unsigned w,uint16_t v)
{
    assert(gf1_pio_access(e,extra,count,p,w,1,&v));
}
static void pio_reg(struct gf1_register_engine *e,struct gf1_register_engine *extra,
                    unsigned count,unsigned r,uint16_t v)
{
    pio_out(e,extra,count,0x343,1,(uint16_t)r);
    pio_out(e,extra,count,0x344,2,v);
}
static void pio_start(struct gf1_register_engine *e,struct gf1_register_engine *extra,
                      unsigned count,unsigned slot,unsigned pan)
{
    pio_out(e,extra,count,0x342,1,(uint16_t)slot);
    pio_reg(e,extra,count,1,0x09f2);
    pio_reg(e,extra,count,5,0x0200);
    pio_reg(e,extra,count,0x0c,(uint16_t)(pan<<8));
    pio_reg(e,extra,count,0x09,0xfff0);
    pio_reg(e,extra,count,0,0x0800);
}

static void test_pio_slots(void)
{
    struct gf1_guest g;
    struct gf1_register_engine e;
    struct gf1_register_engine extra[GF1_PIO_MAX_EXTRA];
    int16_t pcm[2]={0};
    assert(gf1_guest_init(&g,1,free_port,NULL,ram,sizeof(ram)));
    gf1_register_engine_init(&e,&g,NULL,NULL,0);
    gf1_pio_init(extra,GF1_PIO_MAX_EXTRA,&g);
    pio_reg(&e,extra,GF1_PIO_MAX_EXTRA,0x4c,0x0100);
    pio_reg(&e,extra,GF1_PIO_MAX_EXTRA,0x4c,0x0300);
    pio_reg(&e,extra,GF1_PIO_MAX_EXTRA,0x0e,0x1f00);
    ram[0]=16;
    pio_start(&e,extra,GF1_PIO_MAX_EXTRA,0,0);
    pio_start(&e,extra,GF1_PIO_MAX_EXTRA,7,15);
    pio_start(&e,extra,GF1_PIO_MAX_EXTRA,31,15);
    assert(e.sample.playing && extra[6].sample.playing && extra[30].sample.playing);
    assert(gf1_pio_mix(&e,extra,GF1_PIO_MAX_EXTRA,pcm,1)==1);
    assert(pcm[0]==4096 && pcm[1]==8192);
    pio_reg(&e,extra,GF1_PIO_MAX_EXTRA,0x0e,0x0d00);
    assert(e.active_voices==14 && extra[30].active_voices==14);
    pcm[0]=pcm[1]=0;
    assert(gf1_pio_mix(&e,extra,GF1_PIO_MAX_EXTRA,pcm,1)==1);
    assert(pcm[0]==4096 && pcm[1]==4096);
    pio_reg(&e,extra,GF1_PIO_MAX_EXTRA,0x00,0x0300); /* Select stayed at 31. */
    assert(!extra[30].sample.playing && extra[6].sample.playing);
    pio_reg(&e,extra,GF1_PIO_MAX_EXTRA,0x4c,0);
    assert(!e.sample.playing && !extra[6].sample.playing && !extra[30].sample.playing);
    assert(ram[0]==16);
    pio_reg(&e,extra,1,0x4c,0x0100);
    pio_reg(&e,extra,1,0x4c,0x0300);
    pio_start(&e,extra,1,31,15); /* Native preview retains its two-slot limit. */
    assert(!e.sample.playing && !extra[0].sample.playing && !extra[30].sample.playing);
    assert(!gf1_pio_mix(&e,extra,1,pcm,1));
    puts("GF1PIO: slots 0/7/31 overlap, DAC count gate, independent stop, reset and native two-slot scope PASS");
}

int main(void)
{
    struct gf1_guest g;
    struct gf1_register_engine e;
    uint8_t bytes[]={0x20,0xe0,0x7f};
    int16_t pcm[8]={0};
    assert(gf1_guest_init(&g,1,free_port,NULL,ram,sizeof(ram)));
    gf1_register_engine_init(&e,&g,read_byte,bytes,sizeof(bytes));
    reg(&e,0x4c,0x700); reg(&e,0x4c,0x700);
    reg(&e,0x42,0x0020); /* paragraph address = DRAM byte 0x200 */
    reg(&e,0x41,0x2300); /* reverse direction unsupported */
    assert(!gf1_register_pump(&e,3) && ram[0x200]==0);
    out(&e,0x343,1,0x41);
    out(&e,0x345,1,0x21); /* split high lane starts DMA and enables TC status */
    assert(gf1_register_pump(&e,2)==2 && in(&e,0x345,1)==0x21);
    assert(gf1_register_pump(&e,2)==1);
    assert(in(&e,0x344,1)==0); /* low byte doesn't acknowledge TC */
    assert(in(&e,0x344,2)==0x6000 && in(&e,0x345,1)==0x20);
    assert(ram[0x200]==0x20 && ram[0x201]==0xe0 && ram[0x202]==0x7f);

    reg(&e,0x01,0x0400); /* unity at GF1 native rendering cadence */
    reg(&e,0x02,4); reg(&e,0x03,0); /* 0x200 << 9 */
    reg(&e,0x04,4); reg(&e,0x05,0x0600); /* 0x203 << 9 */
    reg(&e,0x0a,4); reg(&e,0x0b,0);
    reg(&e,0x0c,0x0f00);
    reg(&e,0x09,0xfff0);
    out(&e,0x342,1,1); reg(&e,0x00,0);
    assert(!e.sample.playing);
    out(&e,0x342,1,0); reg(&e,0x00,0);
    assert(gf1_sample_mix(&e.sample,pcm,4)==3);
    assert(pcm[0]==0 && pcm[1]==8192 && pcm[2]==0 && pcm[3]==-8192 &&
           pcm[4]==0 && pcm[5]==32512 && pcm[6]==0 && pcm[7]==0);
    out(&e,0x343,1,0x80);
    assert(in(&e,0x345,1)==3);
    reg(&e,0x09,0x0000);
    reg(&e,0x00,0);
    pcm[0]=0; pcm[1]=0;
    assert(gf1_sample_mix(&e.sample,pcm,1)==1 && pcm[1]==0);
    reg(&e,0x09,0xf000); /* half-ish logarithmic amplitude */
    reg(&e,0x00,0);
    pcm[0]=0; pcm[1]=0;
    assert(gf1_sample_mix(&e.sample,pcm,1)==1 && pcm[1]==4104);
    reg(&e,0x09,0xffe0); /* exact gain requested by upstream GUSTONE */
    reg(&e,0x0e,0xcd00); /* 14 timed voices, still only voice 0 renders */
    reg(&e,0x00,0);
    pcm[0]=0; pcm[1]=0;
    assert(e.sample.step==60211 && gf1_sample_mix(&e.sample,pcm,1)==1 && pcm[1]==8175);
    /* The unmodified upstream sequence sets the ramp before voice GO. */
    reg(&e,0x0d,0x0300);
    reg(&e,0x07,0);
    reg(&e,0x08,0xff00);
    reg(&e,0x06,0x3f00);
    reg(&e,0x09,0);
    reg(&e,0x0d,0); reg(&e,0x0d,0);
    assert(e.sample.ramp_delta==14817);
    reg(&e,0x00,0x0800);
    pcm[0]=0; pcm[1]=0;
    assert(gf1_sample_mix(&e.sample,pcm,1)==1 && pcm[1]==0);
    assert(e.sample.volume32==14817);
    for (unsigned i=0;i<160;i++) {
        uint32_t before=e.sample.volume32;
        assert(gf1_sample_mix(&e.sample,pcm,1)==1);
        assert(e.sample.volume32>=before);
    }
    assert(e.sample.volume32==(0xffu<<13) && !e.sample.ramp_delta);
    reg(&e,0x0d,0x4000);
    assert(e.sample.ramp_delta==-14817);
    for (unsigned i=0;i<160;i++) {
        uint32_t before=e.sample.volume32;
        assert(gf1_sample_mix(&e.sample,pcm,1)==1);
        assert(e.sample.volume32<=before);
    }
    assert(e.sample.volume32==0 && !e.sample.ramp_delta);
    reg(&e,0x0d,0x0800); /* unsupported loop safely stays stopped */
    assert(!e.sample.ramp_delta);
    reg(&e,0x4c,0);
    assert(!e.sample.playing && !e.terminal && ram[0x200]==0x20);
    puts("GF1 guest DMA/voice registers to deterministic PCM PASS");
    test_pio_slots();
    return 0;
}
