/* SPDX-License-Identifier: GPL-2.0-only */
#include "sample_engine.h"
#include <assert.h>
#include <stdio.h>

static uint8_t ram[GF1_RAM_BYTES+2];
struct input { uint32_t count, available; };

static int input_byte(void *arg, uint32_t offset, uint8_t *value)
{
    struct input *i=arg;
    assert(offset==i->count);
    if (offset==i->available) return 0;
    *value=(uint8_t)(offset==1 ? 0x80 : 0x7f);
    ++i->count;
    return 1;
}

int main(void)
{
    int16_t pcm[10]={0};
    struct gf1 dev;
    struct gf1_sample_engine s;
    struct input i={0,1};
    uint32_t base=GF1_RAM_BYTES-3;
    ram[0]=0xa5; ram[GF1_RAM_BYTES+1]=0x5a;
    assert(gf1_init(&dev,ram+1,GF1_RAM_BYTES));
    gf1_sample_init(&s,&dev);
    assert(!gf1_upload_begin(&s,base,3));
    assert(gf1_write(&dev,GF1_REGISTER_SELECT,1,GF1_RESET));
    assert(gf1_write(&dev,GF1_DATA_LOW,2,0x700));
    assert(gf1_write(&dev,GF1_DATA_LOW,2,0x700));
    assert(!gf1_upload_begin(&s,base,4));
    assert(gf1_upload_begin(&s,base,3));
    assert(!gf1_sample_start(&s,base,base+3,65536UL,0,0));
    assert(gf1_upload_pump(&s,500,input_byte,&i)==1);
    assert(!gf1_upload_take_complete(&s));
    i.available=3;
    assert(gf1_upload_pump(&s,1,input_byte,&i)==1);
    assert(gf1_upload_pump(&s,1,input_byte,&i)==1);
    assert(!gf1_upload_begin(&s,0,1));
    assert(gf1_upload_take_complete(&s) && !gf1_upload_take_complete(&s));
    assert(gf1_sample_start(&s,base,base+3,65536UL,0,0));
    pcm[0]=20000;
    assert(gf1_sample_mix(&s,pcm,5)==3);
    assert(pcm[0]==32767 && pcm[1]==0 && pcm[2]==-32768L && pcm[3]==0 &&
           pcm[4]==32512 && pcm[5]==0 && pcm[6]==0);
    assert(!gf1_sample_mix(&s,pcm,1));
    assert(gf1_sample_start(&s,base,base+2,32768UL,15,1));
    assert(gf1_sample_mix(&s,pcm,5)==5);
    assert(pcm[1]==32512 && pcm[3]==32512 && pcm[5]==-32768L &&
           pcm[7]==-32768L && pcm[9]==32512);
    i.count=0; i.available=300;
    assert(!gf1_upload_begin(&s,0,300)); /* no writes while test voice is active */
    assert(gf1_write(&dev,GF1_DATA_LOW,2,0));
    assert(!gf1_sample_mix(&s,pcm,1));
    assert(gf1_write(&dev,GF1_DATA_LOW,2,0x700));
    assert(gf1_write(&dev,GF1_DATA_LOW,2,0x700));
    assert(gf1_upload_begin(&s,0,300));
    assert(gf1_upload_pump(&s,500,input_byte,&i)==GF1_UPLOAD_SLICE && !s.complete);
    assert(gf1_upload_pump(&s,500,input_byte,&i)==44 && gf1_upload_take_complete(&s));
    assert(ram[0]==0xa5 && ram[GF1_RAM_BYTES+1]==0x5a);
    puts("GF1 virtual upload and deterministic stereo PCM PASS");
    return 0;
}
