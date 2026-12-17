#include <assert.h>
#include <string.h>
#include <stdio.h>
#include <stdint.h>
#include <stddef.h>
#include "AUISTRUC.H"
#include "ferric_native.c"

unsigned int _linear_rmstack = 0x2000U;
int ferric_native_requested = 1;
int ferric_native_trace_requested;
static unsigned char scratch[4], ringmem[4096];
static uint32_t reg[64], timer, midi_bank[7];
static int midi_test, midi_sticky_stop;
static const unsigned char *pending_midi;
static unsigned pending_midi_len;
void VMPU_DrainHardware(void (*sink)(void *, unsigned), void *ctx)
{
    unsigned i;
    for (i=0; i<pending_midi_len; ++i) sink(ctx, pending_midi[i]);
    pending_midi_len=0;
}
void VMPU_DiscardHardware(void) { pending_midi_len = 0; }
static uint16_t codec[128];
static unsigned reserved, promoted, released, did_start, codec_writes, io_writes;
static unsigned reads, timer_acks;
static int sticky_target, unmask_on_promotion, mix_on_promotion;
static int stuck_timer, reserve_status, route_changed;
static int invalid_cursor, force_cursor = -1;
static int moving_cursor, sticky_global, sticky_volume, defaults_drift;
static unsigned defaults_writes, config_calls;
static int refuse_config, reset_latches_timer;
static int busy, pic_masked = 1, absent, bad_codec, mismatch;
void *NearPtr(unsigned long p) { assert(p == _linear_rmstack); return scratch; }
int __dpmi_simulate_real_mode_procedure_retf(__dpmi_regs *r)
{
    if (r->x.ax==0x1684) { r->x.es=0x1000; r->x.di=0x30; return 0; }
    assert(r->x.cs == 0x1000 && r->x.ip == 0x30);
    if (r->x.ax==0) { r->x.ax=0x0101; r->x.bx=0xfd0d; r->x.cx=0x484c; r->x.dx=0x414c; return 0; }
    assert(r->x.ax==8 && r->x.cx==0x5052);
    r->x.dx=0x414c;
    r->x.ax=0;
    switch (r->x.si) {
    case 0: r->x.bx=4; return 0;
    case 5: r->x.bx=absent?0:1; r->x.ax=absent?1:0; return 0;
    case 1: assert(!reserved && !promoted);
        if (reserve_status) { r->x.ax=reserve_status; return 0; }
        reserved=1; r->x.bx=42; return 0;
    case 2: assert(reserved && r->x.di==42);
        if (route_changed) { r->x.ax=2; return 0; }
        r->x.bx=42; return 0;
    case 3: assert(reserved && !promoted && r->x.di==42); reserved=0; released++; r->x.bx=42; return 0;
    case 4: assert(reserved && !promoted && r->x.di==42); promoted=1;
        if (unmask_on_promotion) pic_masked=0;
        if (defaults_drift) reg[0xa8/4]=0;
        if (mix_on_promotion) reg[0xb0/4]|=0x20;
        r->x.bx=42; return 0;
    case 8:
        assert(midi_test && promoted && did_start && pic_masked && r->x.di==42);
        r->x.bx=NATIVE_MIDI_GRANT; return 0;
    case 6: assert(reserved && promoted && r->x.di==42 && !did_start && !codec_writes);
        assert(!config_calls++);
        if (reset_latches_timer) reg[0xb0/4]=0x8000;
        if (refuse_config) { r->x.ax=7; r->x.bx=0; return 0; }
        r->x.bx=42; return 0;
    default: assert(0); return -1;
    }
}
unsigned long inpd(unsigned int p)
{
    assert(reserved && p>=0xed00 && p<=0xedff);
    reads++;
    if(p==0xedc8)return stuck_timer ? 23 : timer++;
    if(p==0xed80 && busy)return 2;
    if (midi_test && p==0xed84) return reg[0x80/4];
    if (midi_test && p>=0xede0 && (reg[0xa0/4]&31)) {
        assert((reg[0xa0/4]&31)==1);
        return midi_bank[(p-0xede0)/4];
    }
    return reg[(p-0xed00)/4];
}
unsigned inpw(unsigned int p) { assert(p==0xede2); return invalid_cursor ? 0xffff : force_cursor >= 0 ? (unsigned)force_cursor : moving_cursor ? (timer & 1023) : 256; }
int inp(unsigned int p) { assert(p==0xa1); return pic_masked?8:0; }
unsigned long outpd(unsigned int p,unsigned long v)
{
    assert(reserved && promoted && p>=0xed00 && p<=0xedff);
    if (midi_test && (p==0xed80 || p==0xed84)) {
        assert(v==2 && !(reg[0xa0/4]&31));
        if (p==0xed80) reg[0x80/4] |= v; else if (!midi_sticky_stop) reg[0x80/4] &= ~v;
    } else if (midi_test && p>=0xede0) {
        assert((reg[0xa0/4]&31)==1);
        midi_bank[(p-0xede0)/4]=v;
    } else if (p==0xed40 || p==0xed44) {
        unsigned id=v&0x7f;
        if (p==0xed40) { codec_writes++; codec[id]=(v>>16) | (id==0x26 ? 0x0f : 0); }
        reg[(p-0xed00)/4] = ((uint32_t)(bad_codec ? 0xffff :
               (mismatch && id == 2 ? 0xffff : codec[id]))<<16);
    } else if(p==0xedb0){
        assert(v==0x8000 && !codec_writes && !did_start);
        timer_acks++;
        if (!sticky_target)
            reg[(p-0xed00)/4]&=~v;
    } else if (p==0xedd4 || p==0xeda8) {
        assert(pic_masked && !codec_writes && !did_start);
        assert(!reg[0x80/4] && !reg[0xa4/4]);
        assert(v == (p==0xedd4 ? 0x80000001UL : 0));
        defaults_writes++;
        if (!(p==0xedd4 ? sticky_global : sticky_volume))
            reg[(p-0xed00)/4]=v;
    } else if(p==0xed98){
        reg[(p-0xed00)/4]&=~v;
    } else {
        if(p==0xed80){ assert(v==1 && codec_writes==5); did_start++; }
        reg[(p-0xed00)/4]=v;
    }
    io_writes++;
    return v;
}
int outp(unsigned int p,int v) { return outpd(p,v); }
static void init(struct audioout_info_s *a,struct native_card *c)
{
    memset(a,0,sizeof(*a));memset(c,0,sizeof(*c));memset(reg,0,sizeof(reg));
    memset(codec,0,sizeof(codec)); codec[0x26]=0xf; codec[0x7c]=0x4144; codec[0x7e]=0xa6;
    reserved=promoted=released=did_start=codec_writes=io_writes=0;
    invalid_cursor=0; force_cursor=-1;
    reg[0xa8/4]=0x8080;
    reads=timer_acks=defaults_writes=config_calls=0; refuse_config=reset_latches_timer=0; moving_cursor=sticky_global=sticky_volume=defaults_drift=0; sticky_target=unmask_on_promotion=mix_on_promotion=0;
    stuck_timer=reserve_status=route_changed=absent=busy=bad_codec=mismatch=0; pic_masked=1;
    /* AC97 ready flags are read-only, keep them set in the simulated part. */
    a->card_handler=&native_card_info;
    a->card_private_data=c;
    a->freq_card=44100;
}
int main(int argc, char **argv)
{
    struct audioout_info_s a;
    struct native_card c;
    init(&a,&c); absent=1; assert(!native_detect(&a) && !reserved && !io_writes);
    init(&a,&c); assert(native_detect(&a) && a.card_irq==11 && !reserved);
    assert(!ferric_native_buffer(&a,0x3ffff800UL,ringmem,4096,2048));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); assert(a.card_dmasize==4096);
    busy=1;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL && released==1 && !io_writes);
    assert(reads==1 && !promoted);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); stuck_timer=1;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL && released==1 &&
           reads==4102 && !promoted && !io_writes);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reserve_status=4;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL &&
           !reads && !reserved && !promoted && !io_writes);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); route_changed=1;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL &&
           !reads && released==1 && !promoted && !io_writes);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); bad_codec=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted && !released && !did_start);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); mismatch=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted && !released && !did_start);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a);
    assert(ferric_native_arm(&a)==FERRIC_STARTED && did_start==1 && !released);
    assert(defaults_writes==2 && reg[0xd4/4]==0x80000001UL && !reg[0xa8/4]);
    assert(ferric_native_playing(&a) && native_position(&a)==1024);
    {
        static unsigned char dest[4096], expected[4096];
        static const short pcm[] = {1, 2, 3, 4, 5, 6, 7, 8};
        void *saved = a.card_pDmaBuffer;
        unsigned writes = io_writes, saved_bytespersign = a.card_bytespersign;
        memset(dest, 0xa5, sizeof(dest));
        memset(expected, 0xa5, sizeof(expected));
        a.card_pDmaBuffer = (char *)dest;
        a.sampleshift_card = 1;
        a.card_bytespersign = 4;
        a.card_buffer_protection = 64;
        a.card_dmalastput = 0;
        assert(ferric_native_copy_prefix(&a, pcm, 4) == 4 && a.card_dmalastput == 16);
        memcpy(expected, pcm, 16);
        assert(memcmp(dest, expected, sizeof(dest)) == 0);

        /* 72 bytes to cursor; only 8 fit outside the 64-byte guard. */
        a.card_dmalastput = 952;
        assert(ferric_native_copy_prefix(&a, pcm, 4) == 2 && a.card_dmalastput == 960);
        memcpy(expected + 952, pcm, 8);
        assert(memcmp(dest, expected, sizeof(dest)) == 0);
        assert(!ferric_native_copy_prefix(&a, pcm, 1) && a.card_dmalastput == 960);
        assert(memcmp(dest, expected, sizeof(dest)) == 0);

        a.card_dmalastput = 4092;
        assert(ferric_native_copy_prefix(&a, pcm, 3) == 3 && a.card_dmalastput == 8);
        memcpy(expected + 4092, pcm, 4);
        memcpy(expected, (const char *)pcm + 4, 8);
        assert(memcmp(dest, expected, sizeof(dest)) == 0);

        /* Legacy position may synthesize progress; the receipt never does. */
        invalid_cursor = 1;
        assert(native_position(&a) == 12);
        assert(!ferric_native_copy_prefix(&a, pcm, 1) && a.card_dmalastput == 8);
        invalid_cursor = 0;
        reg[0xa0/4] = 1;
        assert(!ferric_native_copy_prefix(&a, pcm, 1) && a.card_dmalastput == 8);
        reg[0xa0/4] = 0;
        reg[0x80/4] = 0;
        assert(!ferric_native_copy_prefix(&a, pcm, 1) && a.card_dmalastput == 8);
        reg[0x80/4] = 1;
        c.adapter.stop_attempted = 1;
        assert(!ferric_native_copy_prefix(&a, pcm, 1) && a.card_dmalastput == 8);
        c.adapter.stop_attempted = 0;
        c.lease.phase = ALI_BOUND;
        assert(!ferric_native_copy_prefix(&a, pcm, 1) && a.card_dmalastput == 8);
        c.lease.phase = ALI_ARMED;
        assert(!ferric_native_copy_prefix(&a, 0, 1));
        assert(!ferric_native_copy_prefix(&a, pcm, 0));
        assert(!ferric_native_copy_prefix(&a, pcm, 1025));
        assert(io_writes == writes && a.card_dmalastput == 8);
        assert(memcmp(dest, expected, sizeof(dest)) == 0);
        a.card_pDmaBuffer = saved;
        a.card_dmalastput = 0;
        a.card_bytespersign = saved_bytespersign;
        puts("MPUCOUNT: native whole-frame prefix, wrap, guard and bogus/stopped cursor refusal PASS");
    }
    {
        unsigned cursor = UINT32_MAX, writes = io_writes;
        a.sampleshift_card = 1;
        a.card_buffer_protection = 64;
        assert(native_exact_window(&a, 240, &cursor) && cursor == 1024);
        assert(!native_exact_window(&a, 241, &cursor)); /* no truncation */
        a.card_dmalastput = 1024;
        assert(!native_exact_window(&a, 1, &cursor)); /* equality ambiguous */
        a.card_dmalastput = 4000;
        assert(native_exact_window(&a, 264, &cursor) && cursor == 1024);
        assert(!native_exact_window(&a, 265, &cursor));
        a.card_dmalastput = 0;
        reg[0xa0/4] = 1;
        assert(!native_exact_window(&a, 1, &cursor));
        reg[0xa0/4] = 0;
        reg[0x80/4] = 0;
        assert(!native_exact_window(&a, 1, &cursor)); /* stopped hardware */
        reg[0x80/4] = UINT32_MAX;
        assert(!native_exact_window(&a, 1, &cursor)); /* floating bus */
        reg[0x80/4] = 1;
        assert(io_writes == writes && !a.card_dmalastput);
    }
    {
        unsigned writes_before = io_writes;
        unsigned snapshot_writes_before;
        a.sampleshift_card = 1;
        a.card_buffer_protection = 64;
        a.card_dmalastput = 0;
        assert(!native_refill_limit(&a, 479));     /* trace disabled */
        assert(!c.trace_refill_invalid && !c.trace_refill_equal &&
               !c.trace_refill_room);
        ferric_native_trace_requested = 1;
        assert(native_refill_limit(&a, 480) == 480);      /* exact fit */
        assert(native_refill_limit(&a, 482) == 480); /* trim only excess */
        assert(!native_refill_limit(&a, 479));     /* partial frame */
        a.card_dmalastput = 1024;
        assert(!native_refill_limit(&a, 2));       /* cursor equality */
        a.card_dmalastput = 4000;
        assert(native_refill_limit(&a, 528) == 528);      /* across the wrap */
        assert(native_refill_limit(&a, 530) == 528);
        assert(a.card_dmalastput == 4000);
        reg[0xa0/4] |= 1;
        assert(!native_refill_limit(&a, 2));       /* wrong voice */
        reg[0xa0/4] &= ~1U;
        assert(io_writes == writes_before);
        a.card_dmalastput = 0;
        assert(c.trace_refill_invalid == 2 && c.trace_refill_equal == 1 &&
               c.trace_refill_room == 2);
        assert(ferric_native_trace_read(&a, 0xe0) == 'F');
        snapshot_writes_before = io_writes;
        assert(ferric_native_trace_read(&a, 0xf2) == 'R');
        assert(ferric_native_trace_read(&a, 0xf3) == 'F');
        assert(ferric_native_trace_read(&a, 0xf4) == 2);
        assert(ferric_native_trace_read(&a, 0xf8) == 1);
        assert(ferric_native_trace_read(&a, 0xfc) == 2);
        assert(ferric_native_trace_read(&a, 0xff) == 0);
        assert(ferric_native_trace_read(&a, 0x100) == -1);
        assert(native_refill_limit(&a, 482) == 480);
        assert(ferric_native_trace_read(&a, 0xfc) == 2); /* latched */
        assert(ferric_native_trace_read(&a, 0xe0) == 'F');
        assert(ferric_native_trace_read(&a, 0xfc) == 3);
        a.card_buffer_protection = 65;
        assert(native_refill_limit(&a, 480) == 478); /* round down to whole stereo frame */
        a.card_dmalastput = 960;
        assert(!native_refill_limit(&a, 2)); /* window fits no frame */
        a.card_buffer_protection = 64;
        a.card_dmalastput = 0;
        assert(io_writes == snapshot_writes_before);
        ferric_native_trace_requested = 0;
    }
    {
        struct native_kick k = {0};
        unsigned writes_before = io_writes;
        native_kick_sample(&k);
        assert(k.first == 256 && k.last == 256 && !k.cursor_moved && k.ticks == 2048);
        assert(k.running == 1 && k.enabled == 1 && !k.pending);
        assert(k.lba == 0x100000UL && k.eso_delta == 0x03ff0eb3UL);
        assert(k.fence_count == NATIVE_FENCE_SAMPLES);
        assert(k.fence[0].cursor == 256 && k.fence[0].usable &&
               k.fence[0].after - k.fence[0].before == 1);
        assert(k.fence[7].before - k.fence[0].before == 7 * 256U);
        {
            struct native_fence_point f = {0};
            native_fence_point(&f, timer - 256U);
            assert(!f.usable);
            reg[0x80/4] = 0;
            native_fence_point(&f, timer);
            assert(!f.usable);
            reg[0x80/4] = 1; reg[0xa0/4] = 1;
            native_fence_point(&f, timer);
            assert(!f.usable && f.cursor == 0xffff);
            reg[0xa0/4] = 0;
        }
        moving_cursor = 1;
        reg[0xd4/4] = 0x80000001U;
        native_kick_sample(&k);
        assert(k.cursor_moved && k.first == k.last && k.global == 0x80000001U);
        moving_cursor = 0;
        k = (struct native_kick){0};
        reg[0xa0/4] |= 1; stuck_timer = 1;
        native_kick_sample(&k);
        assert(k.first == 0xffff && k.last == 0xffff && !k.cursor_moved && !k.ticks);
        assert(k.fence_count == 1 && !k.fence[0].usable);
        assert(k.lba == UINT32_MAX && k.eso_delta == UINT32_MAX);
        reg[0xa0/4] &= ~1U; stuck_timer = 0;
        assert(io_writes == writes_before);
    }
    assert(!native_interrupt(&c));
    assert(ferric_native_trace_read(&a,0xe0)==-1);
    ferric_native_trace_requested=1;
    ferric_native_trace_pcm(&a,(const char *)ringmem,4);
    ringmem[3]=1;
    ferric_native_trace_pcm(&a,(const char *)ringmem,4);
    ringmem[3]=0;
    assert(!native_interrupt(&c) && !c.trace_irqs);
    reg[0xb0/4]=0x20; reg[0x98/4]=5;
    assert(native_interrupt(&c) && reg[0x98/4]==4);
    assert(!timer_acks);
    assert(ferric_native_trace_read(&a,0xe0)=='F');
    assert(ferric_native_trace_read(&a,0xe1)=='A');
    assert(ferric_native_trace_read(&a,0xe3)==1);
    assert(ferric_native_trace_read(&a,0xe5)==1); /* raw CSO=256 */
    assert(ferric_native_trace_read(&a,0xe6)==1); /* IRQs */
    assert(ferric_native_trace_read(&a,0xea)==2); /* PCM blocks */
    assert(ferric_native_trace_read(&a,0xee)==1); /* nonzero blocks */
    reg[0xa0/4]=1;
    assert(ferric_native_trace_read(&a,0xe0)=='F');
    assert(ferric_native_trace_read(&a,0xe3)==0);
    assert(ferric_native_trace_read(&a,0xe4)==0xff);
    ferric_native_trace_requested=0;

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xb0/4]=0x8000;
    assert(ferric_native_arm(&a)==FERRIC_STARTED && promoted &&
           timer_acks==1 && did_start==1 && !released && !reg[0xb0/4]);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xb0/4]=0x8020;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL &&
           !promoted && !io_writes && released==1);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xb0/4]=0x8000; reg[0x98/4]=2;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL &&
           !promoted && !io_writes && released==1);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xb0/4]=0x8000; sticky_target=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted &&
           timer_acks==1 && !codec_writes && !did_start && !released);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xb0/4]=0x8000; unmask_on_promotion=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted &&
           !io_writes && !released);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xb0/4]=0x8000; mix_on_promotion=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted &&
           !io_writes && !released);
    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xd4/4]=0x80000001U; reg[0xa8/4]=0;
    assert(ferric_native_arm(&a)==FERRIC_STARTED && did_start && !defaults_writes);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xd4/4]=2;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL && released && !promoted && !io_writes);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); reg[0xa8/4]=0x1234;
    assert(ferric_native_arm(&a)==FERRIC_CLEAN_REFUSAL && released && !promoted && !io_writes);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); defaults_drift=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted && !released && !io_writes);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); sticky_global=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted && !released && defaults_writes==1 && !codec_writes && !did_start);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); sticky_volume=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && promoted && !released && defaults_writes==2 && !codec_writes && !did_start);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    native_rate(&a); refuse_config=1;
    assert(ferric_native_arm(&a)==FERRIC_RETAIN && config_calls==1 && promoted &&
           !released && !defaults_writes && !codec_writes && !did_start);

    init(&a,&c); assert(native_detect(&a));
    assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
    a.freq_card=48000;
    native_rate(&a); reset_latches_timer=1; reg[0xb0/4]=0x8000;
    assert(ferric_native_arm(&a)==FERRIC_STARTED && config_calls==1 &&
           did_start==1 && timer_acks==2 && !reg[0xb0/4]);

    {
        static const unsigned char on[] = {0xc0,24,0x90,60,0xf8,110};
        static const unsigned char off[] = {60,0}; /* running status, zero velocity */
        midi_test=1;
        assert(!ferric_native_midi_setup(&a,0x100000));
        assert(ferric_native_midi_setup(&a,0x200000));
        assert(!ferric_native_midi_setup(&a,0x300000));
        pic_masked=0;
        pending_midi=on; pending_midi_len=sizeof on;
        ferric_native_midi_tick(&a);
        assert(reg[0x80/4]==3 && reg[0xa4/4]==1 && !(reg[0xa0/4]&31));
        assert(midi_bank[1]==0x200000+2*ALI_BUILTIN_STRIDE);
        assert(reg[0xe4/4]==0x100000);
        pending_midi=off; pending_midi_len=sizeof off;
        ferric_native_midi_tick(&a);
        assert(reg[0x80/4]==1 && reg[0xa4/4]==1 && !(reg[0xa0/4]&31));
        assert(reg[0xe4/4]==0x100000);
    }

    /* Exporter output from the actual SF2 fixture, not a handcrafted bank. */
    if (argc == 2) {
        static uint8_t bank[8192];
        static const uint8_t on[] = {0xc0,0,0x90,60,100};
        static const uint8_t off[] = {0x80,60,0};
        unsigned bytes;
        const uint8_t *r;
        FILE *f = fopen(argv[1],"rb");
        assert(f);
        bytes = (unsigned)fread(bank,1,sizeof(bank),f);
        assert(bytes < sizeof(bank) && !ferror(f));
        fclose(f);
        assert(asb_validate(bank,bytes) && !asb_validate(bank,bytes-1));
        r = asb_row(bank,0);
        memset(&hw_midi,0,sizeof(hw_midi)); /* simulated cold test boot */
        midi_test = 0;
        init(&a,&c); assert(native_detect(&a));
        assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
        a.freq_card=48000;
        native_rate(&a);
        assert(ferric_native_arm(&a)==FERRIC_STARTED);
        midi_test = 1;
        assert(!ferric_native_sf_setup(&a,0x100000,bank,bytes));
        assert(!ferric_native_sf_setup(&a,0x200000,bank,bytes-1));
        assert(ferric_native_sf_setup(&a,0x200000,bank,bytes));
        assert(ferric_native_bank_read(&a,0xcb)==-1);
        assert(!ferric_native_sf_second(&a,0x200000,bank,bytes));
        assert(ferric_native_sf_second(&a,0x300000,bank,bytes));
        assert(ferric_native_bank_read(&a,0xcb)==1);
        pic_masked = 0;
        pending_midi=on; pending_midi_len=sizeof on;
        ferric_native_midi_tick(&a);
        assert(reg[0x80/4]==3 && reg[0xa4/4]==1 && !(reg[0xa0/4]&31));
        assert(midi_bank[1]==0x200000+asb_u32(r+8));
        assert(midi_bank[2]==(((uint32_t)asb_u16(r+12)<<16)|asb_u16(r+16+60*2)));
        assert(reg[0xe4/4]==0x100000);
        pending_midi=off; pending_midi_len=sizeof off;
        ferric_native_midi_tick(&a);
        assert(reg[0x80/4]==1 && reg[0xe4/4]==0x100000);
        pending_midi=on; pending_midi_len=sizeof on;
        ferric_native_midi_tick(&a);
        assert(reg[0x80/4]==3);
        assert(ferric_native_bank_write(&a,0xce,0x12)); /* no key */
        assert(ferric_native_bank_read(&a,0xcb)==1);
        assert(ferric_native_bank_write(&a,0xcc,0x46));
        assert(ferric_native_bank_write(&a,0xcd,0x42));
        assert(ferric_native_bank_write(&a,0xce,0x12));
        assert(ferric_native_bank_read(&a,0xcb)==0x80);
        pending_midi=on; pending_midi_len=sizeof on; /* queued before switch */
        ferric_native_midi_tick(&a);
        assert(ferric_native_bank_read(&a,0xcb)==2 && !pending_midi_len);
        assert(reg[0x80/4]==1 && reg[0xe4/4]==0x100000);
        pending_midi=on; pending_midi_len=sizeof on;
        ferric_native_midi_tick(&a);
        assert(midi_bank[1]==0x300000+asb_u32(r+8));
        assert(reg[0x80/4]==3 && reg[0xa4/4]==1);
        midi_sticky_stop=1;
        assert(ferric_native_bank_write(&a,0xcc,0x46));
        assert(ferric_native_bank_write(&a,0xcd,0x42));
        assert(ferric_native_bank_write(&a,0xce,0x11));
        ferric_native_midi_tick(&a);
        assert(ferric_native_bank_read(&a,0xcb)==0xff && hw_midi.active==2);
        assert(hw_midi.physical==0x300000 && reg[0x80/4]==3 && reg[0xe4/4]==0x100000);
        {
            static uint8_t incoming[8192];
            unsigned i;
            memset(&hw_midi,0,sizeof(hw_midi));
            midi_test = midi_sticky_stop = 0;
            init(&a,&c); assert(native_detect(&a));
            assert(ferric_native_buffer(&a,0x100000,ringmem,4096,2048));
            a.freq_card=48000; native_rate(&a);
            assert(ferric_native_arm(&a)==FERRIC_STARTED);
            midi_test=1;
            assert(ferric_native_sf_setup(&a,0x04000000,bank,bytes));
            assert(!ferric_native_sf_live(&a,0x04800000,bank,70,incoming,71));
            assert(ferric_native_sf_live(&a,0x08000000,bank,70,incoming,71));
            pic_masked=0;
            assert(ferric_native_bank_read(&a,0xd0)=='L');
            assert(ferric_native_bank_write(&a,0xcc,0x46));
            assert(ferric_native_bank_write(&a,0xcd,0x42));
            assert(ferric_native_bank_write(&a,0xd5,1));
            assert(ferric_native_bank_read(&a,0xd1)==2);
            assert(ferric_native_bank_read(&a,0xd2)==71);
            for (i=0;i<4;i++) assert(ferric_native_bank_write(&a,0xd6+i,(bytes>>(i*8))&255U));
            assert(ferric_native_bank_write(&a,0xcc,0x46));
            assert(ferric_native_bank_write(&a,0xcd,0x42));
            assert(ferric_native_bank_write(&a,0xd5,2)); /* invalid file */
            assert(ferric_native_bank_read(&a,0xcb)==1 && !hw_midi.receiving);
            assert(ferric_native_bank_write(&a,0xcc,0x46));
            assert(ferric_native_bank_write(&a,0xcd,0x42));
            assert(ferric_native_bank_write(&a,0xd5,1));
            memcpy(incoming,bank,bytes); /* mock the foreground XMS Move */
            for (i=0;i<4;i++) assert(ferric_native_bank_write(&a,0xd6+i,(bytes>>(i*8))&255U));
            assert(ferric_native_bank_write(&a,0xcc,0x46));
            assert(ferric_native_bank_write(&a,0xcd,0x42));
            assert(ferric_native_bank_write(&a,0xd5,2));
            assert(ferric_native_bank_read(&a,0xcb)==0x80);
            assert(hw_midi.bank==bank);
            ferric_native_midi_tick(&a);
            assert(ferric_native_bank_read(&a,0xcb)==2 && hw_midi.bank==incoming);
            assert(reg[0xe4/4]==0x100000 && reg[0x80/4]==1);
        }
    }

    return 0;
}
