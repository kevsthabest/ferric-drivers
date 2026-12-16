/* SPDX-License-Identifier: GPL-2.0-only */
#include "intelligent.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

struct output { uint8_t bytes[32]; unsigned count; int block; };
static int sink(void *ctx, const uint8_t *bytes, unsigned n)
{
    struct output *out = ctx;
    if (out->block) return 0;
    assert(out->count + n <= sizeof(out->bytes));
    memcpy(out->bytes + out->count,bytes,n);
    out->count += n;
    return 1;
}

static void command(struct mpu401 *m, unsigned cmd)
{
    assert(mpu401_command(m,(uint8_t)cmd));
    assert(mpu401_read(m)==0xfe);
}

int main(void)
{
    struct mpu401 m;
    struct output o = {{0},0,0};
    unsigned i;
    mpu401_init(&m,sink,&o);
    assert(mpu401_status(&m)==0xbf && mpu401_read(&m)==0xff);
    command(&m,0xac); assert(mpu401_read(&m)==0x15);
    command(&m,0xad); assert(mpu401_read(&m)==1);
    command(&m,0xe0); assert(mpu401_data(&m,90));
    command(&m,0xaf); assert(mpu401_read(&m)==90);
    command(&m,0xc4); assert(m.timebase==96);
    assert(!mpu401_command(&m,0x8f)); /* conductor not implemented */
    command(&m,0xec); assert(mpu401_data(&m,3));
    command(&m,0x08);
    assert(!mpu401_data(&m,2)); /* only after reading the track request */
    assert(mpu401_read(&m)==0xf0);
    assert(mpu401_data(&m,2) && mpu401_data(&m,0x90) &&
           mpu401_data(&m,60) && mpu401_data(&m,90));
    assert(mpu401_read(&m)==0xf1);
    assert(mpu401_data(&m,0) && mpu401_data(&m,0xc1) && mpu401_data(&m,5));
    assert(o.count==2 && o.bytes[0]==0xc1 && o.bytes[1]==5);
    assert(mpu401_read(&m)==0xf1);
    assert(mpu401_data(&m,1) && mpu401_data(&m,0xfc));
    mpu401_tick(&m); assert(o.count==2);
    o.block=1;
    mpu401_tick(&m); assert(o.count==2 && mpu401_read(&m)==0xff);
    o.block=0;
    mpu401_tick(&m); assert(o.count==5 && o.bytes[2]==0x90 && o.bytes[3]==60);
    assert(mpu401_read(&m)==0xf0);
    assert(mpu401_data(&m,0) && mpu401_data(&m,60) && mpu401_data(&m,0));
    assert(o.count==8 && o.bytes[5]==0x90 && o.bytes[7]==0);
    assert(mpu401_read(&m)==0xf0);
    assert(mpu401_data(&m,1) && mpu401_data(&m,0xfc));
    mpu401_tick(&m); assert(mpu401_read(&m)==0xfc && !m.playing);
    command(&m,0x3f);
    assert(mpu401_data(&m,0xb0) && o.count==9 && o.bytes[8]==0xb0);
    command(&m,0xff);
    assert(!m.uart && m.tempo==100 && m.timebase==120);
    for (i=0;i<8;++i) assert(mpu401_command(&m,0xac));
    assert(mpu401_status(&m)==0x7f && !mpu401_command(&m,0xad));
    for (i=0;i<8;++i) {
        assert(mpu401_read(&m)==0xfe);
        assert(mpu401_read(&m)==0x15);
    }
    assert(mpu401_status(&m)==0xbf);
    puts("MPU401: handshake, routing, timing and FIFO tests PASS");
}
