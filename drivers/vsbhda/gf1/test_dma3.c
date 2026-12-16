/* SPDX-License-Identifier: GPL-2.0-only */
#include "dma3.h"
#include <assert.h>
#include <stdio.h>
static uint8_t ram[GF1_RAM_BYTES];
static int free_port(void *c, unsigned p) { (void)c; (void)p; return 0; }
struct mem { unsigned calls; };
static int read_memory(void *c, uint32_t phys, uint8_t *v)
{
    struct mem *m=c;
    static const uint32_t pos[]={0x12fffe,0x12ffff,0x120000};
    static const uint8_t bytes[]={0x20,0xe0,0x7f};
    assert(m->calls<3 && phys==pos[m->calls]);
    *v=bytes[m->calls++];
    return 1;
}
static void dma_out(struct gf1_dma3 *d,unsigned p,uint8_t v)
{
    assert(gf1_dma3_port(d,p,1,&v));
}
static void out(struct gf1_dma3 *d,unsigned p,unsigned w,uint16_t v)
{
    assert(gf1_dma3_gf1(d,p,w,1,&v));
}
static void reg(struct gf1_dma3 *d,unsigned r,uint16_t v)
{
    out(d,0x343,1,(uint16_t)r); out(d,0x344,2,v);
}

int main(void)
{
    struct gf1_guest g;
    struct gf1_dma3 d;
    struct mem m={0};
    int16_t pcm[6]={0};
    uint16_t result;
    uint8_t v=5;
    assert(gf1_guest_init(&g,1,free_port,NULL,ram,sizeof(ram)));
    gf1_dma3_init(&d,&g,read_memory,&m);
    assert(!gf1_dma3_port(&d,0x0a,1,&v)); /* preserve SB DMA1 */
    assert(!gf1_dma3_port(&d,0x02,1,&v));
    reg(&d,0x4c,0x700); reg(&d,0x4c,0x700);
    reg(&d,0x42,0x20); reg(&d,0x41,0x2100);
    assert(!gf1_dma3_pump(&d,4));
    dma_out(&d,0x0a,7);
    dma_out(&d,0x0c,0);
    dma_out(&d,0x06,0xfe); dma_out(&d,0x06,0xff);
    dma_out(&d,0x07,2); dma_out(&d,0x07,0);
    dma_out(&d,0x82,0x12);
    dma_out(&d,0x0b,0x5b); /* auto-init mode unsupported */
    reg(&d,0x41,0x2100); assert(!gf1_dma3_pump(&d,4));
    dma_out(&d,0x0b,0x4b);
    reg(&d,0x41,0x2100); assert(!gf1_dma3_pump(&d,4) && !m.calls);
    dma_out(&d,0x0a,3);
    assert(gf1_dma3_pump(&d,2)==2 && !gf1_dma3_take_irq(&d,0,1));
    assert(gf1_dma3_pump(&d,4)==1 && d.address==1 && d.count==0xffff);
    assert(!gf1_dma3_take_irq(&d,0x80,1) && !gf1_dma3_take_irq(&d,0,0));
    assert(gf1_dma3_take_irq(&d,0,1) && !gf1_dma3_take_irq(&d,0,1));
    assert(!gf1_dma3_eoi(&d,5)); /* preserve SB IRQ5 */
    assert(gf1_dma3_gf1(&d,0x344,2,0,&result) && result==0x6000);
    assert(gf1_dma3_eoi(&d,7) && !gf1_dma3_take_irq(&d,0,1));
    reg(&d,0x01,0x0400);
    reg(&d,0x02,4); reg(&d,0x03,0);
    reg(&d,0x04,4); reg(&d,0x05,0x0600);
    reg(&d,0x0a,4); reg(&d,0x0b,0);
    reg(&d,0x0c,0x0f00); reg(&d,0x09,0xfff0); reg(&d,0x00,0);
    assert(gf1_sample_mix(&d.gf1.sample,pcm,3)==3);
    assert(pcm[0]==0 && pcm[1]==8192 && pcm[2]==0 && pcm[3]==-8192 &&
           pcm[4]==0 && pcm[5]==32512);
    puts("GF1 virtual 8237 channel 3, IRQ7 and stereo PCM PASS");
    return 0;
}
