/* SPDX-License-Identifier: GPL-2.0-only */
#include "intelligent.h"
#include "guest_bus.h"
#ifdef NDEBUG
#error MPU transcript replay requires assertions
#endif
#include <assert.h>
#include <stdio.h>
#include <string.h>

struct output { uint8_t bytes[MPU401_DIRECT_CAP + 32]; unsigned count; int block; };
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

static void clock_replay(void)
{
    struct mpu401 m;
    struct output o = {{0},0,0};
    unsigned i, ticks = 0;
    mpu401_init(&m,sink,&o);
    command(&m,0xec); assert(mpu401_data(&m,1));
    command(&m,0x08); assert(mpu401_read(&m)==0xf0);
    assert(mpu401_data(&m,2) && mpu401_data(&m,0x90) &&
           mpu401_data(&m,60) && mpu401_data(&m,127));
    assert(!mpu401_advance_us(&m,4999));
    assert(!mpu401_advance_us(&m,MPU401_MAX_STEP_US+1));
    assert(mpu401_advance_us(&m,1)==1 && o.count==0);
    assert(mpu401_advance_us(&m,4999)==0 && o.count==0);
    assert(mpu401_advance_us(&m,1)==1 && o.count==3);
    assert(mpu401_read(&m)==0xf0);
    command(&m,0xe0); assert(mpu401_data(&m,123));
    command(&m,0xc4);
    for (i=0;i<1000;++i) ticks += mpu401_advance_us(&m,1000);
    assert(ticks==196 && m.phase==48000000UL);
    command(&m,0x04); assert(!m.phase && !mpu401_advance_us(&m,100000));
    command(&m,0xe0); assert(mpu401_data(&m,255));
    command(&m,0xc8);
    command(&m,0x08);
    assert(mpu401_advance_us(&m,100000)==81 && m.phase==36000000UL);
    assert(mpu401_advance_us(&m,100000)==82 && m.phase==12000000UL);
    command(&m,0xff); assert(!m.phase && !m.playing);
}

static void direct_replay(void)
{
    struct mpu401 m;
    struct output o = {{0},0,0};
    unsigned i;
    mpu401_init(&m,sink,&o);
    command(&m,0xd2);
    assert(!mpu401_data(&m,60));
    assert(mpu401_data(&m,0x92) && mpu401_data(&m,60));
    o.block=1;
    assert(!mpu401_data(&m,127) && !o.count);
    o.block=0;
    assert(mpu401_data(&m,127) && o.count==3);
    command(&m,0xd2);
    assert(mpu401_data(&m,60) && mpu401_data(&m,0));
    assert(o.count==6 && o.bytes[3]==0x92 && o.bytes[5]==0);
    command(&m,0xdf);
    assert(mpu401_data(&m,0xf2) && mpu401_data(&m,1) && mpu401_data(&m,2));
    assert(o.count==9 && o.bytes[6]==0xf2);
    command(&m,0xdf);
    assert(mpu401_data(&m,0xf0));
    for (i=0;i<MPU401_DIRECT_CAP-2;++i) assert(mpu401_data(&m,0x10));
    assert(mpu401_data(&m,0xf7) && o.count==9+MPU401_DIRECT_CAP);
    assert(o.bytes[9]==0xf0 && o.bytes[o.count-1]==0xf7);
    command(&m,0xdf);
    assert(mpu401_data(&m,0xf0));
    for (i=0;i<MPU401_DIRECT_CAP-2;++i) assert(mpu401_data(&m,0x10));
    assert(!mpu401_data(&m,0x10) && o.count==9+MPU401_DIRECT_CAP);
    command(&m,0xff);
    command(&m,0xd2);
    assert(!mpu401_data(&m,60));
}

static uint8_t port_in(struct mpu401_bus *bus, uint16_t port)
{
    uint8_t v = 0;
    assert(mpu401_bus_read(bus,port,&v));
    return v;
}

static void guest_irq_replay(void)
{
    struct mpu401_bus bus;
    struct output o = {{0},0,0};
    uint8_t v = 0x11;
    unsigned i;
    mpu401_bus_init(&bus,0x330,sink,&o);
    assert(!mpu401_bus_write(&bus,0x220,0xff));
    assert(!mpu401_bus_read(&bus,0x220,&v) && v==0x11);
    assert(port_in(&bus,0x331)==0xbf);

    assert(mpu401_bus_write(&bus,0x331,0xac));
    assert(!mpu401_bus_take_irq(&bus,4,0,1));
    assert(!mpu401_bus_take_irq(&bus,0,2,1));
    assert(!mpu401_bus_take_irq(&bus,0,0,0));
    assert(port_in(&bus,0x331)==0x3f);
    assert(mpu401_bus_take_irq(&bus,0,0,1));
    assert(mpu401_bus_eoi(&bus,MPU401_EOI_SLAVE));
    assert(!mpu401_bus_eoi(&bus,MPU401_EOI_SLAVE));
    assert(port_in(&bus,0x330)==0xfe && port_in(&bus,0x330)==0x15);
    assert(mpu401_bus_write(&bus,0x331,0xad));
    assert(!mpu401_bus_take_irq(&bus,0,0,1)); /* cascade still servicing */
    assert(mpu401_bus_eoi(&bus,MPU401_EOI_MASTER));
    assert(mpu401_bus_take_irq(&bus,0,0,1));
    assert(mpu401_bus_eoi(&bus,MPU401_EOI_MASTER)); /* test reverse order */
    assert(mpu401_bus_eoi(&bus,MPU401_EOI_SLAVE));
    assert(!mpu401_bus_take_irq(&bus,0,0,1)); /* EOI isn't a fresh edge */
    assert(port_in(&bus,0x330)==0xfe && port_in(&bus,0x330)==0x01);

    assert(mpu401_bus_write(&bus,0x331,0xec));
    assert(mpu401_bus_write(&bus,0x330,1));
    assert(port_in(&bus,0x330)==0xfe);
    assert(mpu401_bus_write(&bus,0x331,0x08));
    assert(port_in(&bus,0x330)==0xfe && port_in(&bus,0x330)==0xf0);
    assert(!mpu401_bus_take_irq(&bus,0,0,1)); /* polling drained the edge */
    assert(mpu401_bus_write(&bus,0x330,2));
    assert(mpu401_bus_write(&bus,0x330,0x90));
    assert(mpu401_bus_write(&bus,0x330,0x3c));
    assert(mpu401_bus_write(&bus,0x330,0x40));
    for (i=0;i<9;++i) assert(mpu401_bus_advance_us(&bus,1000)==(unsigned)(i==4));
    assert(!mpu401_bus_take_irq(&bus,0,0,1) && o.count==0);
    assert(mpu401_bus_advance_us(&bus,1000)==1 && o.count==3);
    assert(mpu401_bus_take_irq(&bus,0,0,1));
    assert(port_in(&bus,0x330)==0xf0);
    assert(mpu401_bus_write(&bus,0x331,0xff));
    assert(!mpu401_bus_take_irq(&bus,0,0,1)); /* reset is not guest EOI */
    assert(mpu401_bus_eoi(&bus,MPU401_EOI_MASTER));
    assert(mpu401_bus_eoi(&bus,MPU401_EOI_SLAVE));
    assert(port_in(&bus,0x330)==0xfe);
    assert(!mpu401_bus_take_irq(&bus,0,0,1));
    assert(mpu401_bus_write(&bus,0x331,0x3f));
    assert(!mpu401_bus_take_irq(&bus,0,0,1)); /* UART ACK is polled */
    assert(port_in(&bus,0x330)==0xfe);
    assert(mpu401_bus_write(&bus,0x330,0xb0) && o.count==4);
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
    clock_replay();
    direct_replay();
    guest_irq_replay();
    puts("MPU401: handshake, routing, timing and FIFO tests PASS");
    return 0;
}
