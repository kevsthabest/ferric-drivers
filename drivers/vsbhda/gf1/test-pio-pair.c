#include "register_engine.h"
#include <assert.h>
#include <stdio.h>

static struct gf1_guest g;
static struct gf1_register_engine v0,v1;
static uint8_t dram[GF1_RAM_BYTES];
static int unclaimed(void *ctx, unsigned port) { (void)ctx; (void)port; return 0; }
static void out(unsigned port,unsigned width,uint16_t value) {
    assert(gf1_pio_pair_access(&v0,&v1,port,width,1,&value));
}
static void reg(unsigned r,uint16_t value) {
    out(0x343,1,r);
    out(0x344,2,value);
}
static void fill(unsigned first,unsigned byte) {
    unsigned i;
    for (i=0;i<4;++i) {
        reg(0x43,first+i); reg(0x44,0); out(0x347,1,byte);
    }
}
static void voice(unsigned index,unsigned first,unsigned pan) {
    out(0x342,1,index);
    reg(0x01,1024);
    reg(0x02,0); reg(0x03,first<<9);
    reg(0x04,0); reg(0x05,(first+4)<<9);
    reg(0x0a,0); reg(0x0b,first<<9);
    reg(0x0c,pan<<8);
    reg(0x09,0xfff0);
    reg(0x00,0x0800);
}
int main(void) {
    int16_t pcm[32]={0};
    unsigned i;
    assert(gf1_guest_init(&g,1,unclaimed,NULL,dram,sizeof(dram)));
    gf1_register_engine_init(&v0,&g,NULL,NULL,0);
    gf1_pio_voice1_init(&v1,&g);
    reg(0x4c,0x0100); reg(0x4c,0x0300);
    reg(0x0e,0x0d00);
    assert(v0.active_voices==14 && v1.active_voices==14);
    fill(0,40); fill(16,196);
    voice(0,0,0); voice(1,16,15);
    assert(gf1_pio_pair_mix(&v0,&v1,pcm,8)==8);
    for (i=0;i<16;i+=2) { assert(pcm[i]==10240); assert(pcm[i+1]==-15360); }
    reg(0x00,0x0300); /* voice 1 stops; voice 0 remains active */
    assert(gf1_pio_pair_mix(&v0,&v1,pcm+16,8)==8);
    for (i=16;i<32;i+=2) { assert(pcm[i]==10240); assert(pcm[i+1]==0); }
    reg(0x4c,0);
    assert(!gf1_pio_pair_mix(&v0,&v1,pcm,8));
    puts("GF1 paired PIO voices: independent signed stereo, stop and reset PASS");
    return 0;
}
