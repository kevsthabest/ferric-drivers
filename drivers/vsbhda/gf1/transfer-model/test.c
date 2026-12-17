/* SPDX-License-Identifier: GPL-2.0-only */
#include "transfer.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

enum { WINDOW_BASE = 0x5000, WINDOW_BYTES = 0x14000, DRAM_BYTES = 0x100000 };
static uint8_t guest[WINDOW_BYTES], dram[DRAM_BYTES], expect[DRAM_BYTES];
static uint32_t next_offset, fail_at;
static unsigned reads;
static bool read_byte(void *opaque, uint32_t offset, uint8_t *byte)
{
    const uint8_t *src = opaque;
    assert(offset < sizeof guest && offset == next_offset);
    ++reads;
    if (offset == fail_at) return false;
    ++next_offset;
    *byte = src[offset];
    return true;
}

static struct gf1t_program program(uint32_t gen, uint32_t start, uint32_t dst,
                                   uint32_t bytes, uint8_t control)
{
    assert(bytes && bytes <= 65536u && !(dst & 15u));
    return (struct gf1t_program){
        .generation=gen, .page=(uint8_t)(start >> 16), .address=(uint16_t)start,
        .count_minus_one=(uint16_t)(bytes - 1), .dram_paragraph=(uint16_t)(dst >> 4),
        .mode=0x4b, .control=control, .programmed=true
    };
}

static unsigned finish(struct gf1t_transfer *t, uint32_t gen)
{
    unsigned total=0;
    while (t->state == GF1T_ACTIVE) {
        unsigned copied=gf1t_pump(t,gen,false,false,999999u);
        assert(copied && copied <= GF1T_SLICE);
        total += copied;
    }
    assert(t->state == GF1T_DONE && total <= 65536u);
    return total;
}

int main(void)
{
    struct gf1t_transfer t = {0};
    struct gf1t_fixture f = {WINDOW_BASE,WINDOW_BYTES,dram,sizeof dram,read_byte,guest};
    struct gf1t_program a = program(1,0x5100,0x0200,4097,0x21);
    struct gf1t_program b = program(2,0x8000,0xe000,8195,0x81);
    struct gf1t_program p;
    unsigned i;
    for (i=0;i<sizeof guest;++i) guest[i]=(uint8_t)((i*97u) ^ (i>>5));
    memset(dram,0xd3,sizeof dram);
    memcpy(expect,dram,sizeof dram);
    f.window_bytes=UINT32_MAX;
    assert(!gf1t_init(&t,f));
    f.window_bytes=WINDOW_BYTES;
    assert(gf1t_init(&t,f));
    p=a; p.generation=0; assert(!gf1t_begin(&t,p));
    p=a; p.programmed=false; assert(!gf1t_begin(&t,p));
    p=a; p.masked=true; assert(!gf1t_begin(&t,p));
    p=a; p.mode=0x5b; assert(!gf1t_begin(&t,p)); /* auto-init */
    p=a; p.mode=0x47; assert(!gf1t_begin(&t,p)); /* wrong direction */
    p=a; p.control=0x41; assert(!gf1t_begin(&t,p)); /* unsupported width */
    p=a; p.control=0x03; assert(!gf1t_begin(&t,p)); /* unsupported direction */
    p=program(1,0x4fff,0x200,1,1); assert(!gf1t_begin(&t,p));
    p=program(1,0x18fff,0x200,2,1); assert(!gf1t_begin(&t,p));
    p=program(1,0xffff,0x200,2,1); assert(!gf1t_begin(&t,p));
    p=program(1,0x6000,0xffff0,17,1); assert(!gf1t_begin(&t,p));
    assert(!reads && !memcmp(dram,expect,sizeof dram));
    next_offset=0x100; fail_at=UINT32_MAX;
    assert(gf1t_begin(&t,a) && !gf1t_begin(&t,b));
    assert(gf1t_pump(&t,1,false,false,0)==0 && !reads);
    assert(gf1t_pump(&t,1,false,false,4097)==256);
    assert(!gf1t_pump(&t,1,true,false,256) && reads==256);
    assert(!gf1t_take_tc(&t,1));
    assert(finish(&t,1)==4097-256 && reads==4097);
    memcpy(expect+0x200,guest+0x100,4097);
    assert(!memcmp(dram,expect,sizeof dram));
    assert(!gf1t_begin(&t,b) && !gf1t_take_tc(&t,2));
    assert(gf1t_take_tc(&t,1) && !gf1t_take_tc(&t,1) && !gf1t_begin(&t,a));
    next_offset=0x3000;
    assert(gf1t_begin(&t,b) && finish(&t,2)==8195);
    for (i=0;i<8195;++i) expect[0xe000+i]=guest[0x3000+i]^0x80u;
    assert(reads==4097+8195 && !memcmp(dram,expect,sizeof dram));
    assert(gf1t_take_tc(&t,2) && !gf1t_take_tc(&t,2));

    p=program(3,0x5100,0x20000,32,1); next_offset=0x100;
    assert(gf1t_begin(&t,p) && gf1t_pump(&t,3,false,false,5)==5);
    assert(!gf1t_pump(&t,4,true,false,256) && t.state==GF1T_CANCELED);
    assert(!gf1t_pump(&t,3,false,false,256) && !gf1t_take_tc(&t,3));
    assert(!gf1t_begin(&t,p) && t.copied==5);
    memcpy(expect+0x20000,guest+0x100,5);
    assert(!memcmp(dram,expect,sizeof dram));

    p=program(4,0x5100,0x21000,32,1); next_offset=0x100;
    assert(gf1t_begin(&t,p) && gf1t_pump(&t,4,false,false,3)==3);
    assert(!gf1t_pump(&t,4,false,true,256) && t.state==GF1T_CANCELED);
    assert(!gf1t_pump(&t,4,false,false,256) && !gf1t_take_tc(&t,4));
    assert(t.copied==3);
    memcpy(expect+0x21000,guest+0x100,3);
    assert(!memcmp(dram,expect,sizeof dram));

    p=program(5,0x5100,0x22000,32,1); next_offset=0x100; fail_at=0x104;
    assert(gf1t_begin(&t,p) && gf1t_pump(&t,5,false,false,256)==4);
    assert(t.state==GF1T_READ_ERROR && t.copied==4);
    assert(!gf1t_pump(&t,5,false,false,256) && !gf1t_take_tc(&t,5));
    assert(!gf1t_begin(&t,p));
    memcpy(expect+0x22000,guest+0x100,4);
    assert(!memcmp(dram,expect,sizeof dram));

    /* 8237 N-1=FFFF is a full page, not zero, if no wrapping is required. */
    p=program(6,0x10000,0x30000,65536,1); next_offset=0xb000;
    assert(!gf1t_begin(&t,p)); /* first tested window ends inside this page */
    {
        static uint8_t full[65536];
        for (i=0;i<sizeof full;++i) full[i]=(uint8_t)(i ^ (i>>8));
        f.window_base=0x10000; f.window_bytes=sizeof full; f.context=full;
        next_offset=0; fail_at=UINT32_MAX;
        assert(gf1t_init(&t,f) && gf1t_begin(&t,p) && finish(&t,6)==65536);
        assert(gf1t_take_tc(&t,6));
        memcpy(expect+0x30000,full,65536);
        assert(!memcmp(dram,expect,sizeof dram));
    }
    puts("GF1TRANSFER: two repeatable uploads, sliced full page, stale/mask/STOP/read error and polling TC PASS");
    return 0;
}
