/* SPDX-License-Identifier: GPL-2.0-only */
#include "ali_midi_policy.h"
#include <assert.h>
#include <stdio.h>

struct fake {
    unsigned starts, releases, stops, controls, bank, program, last_v, count, fail;
    uint32_t allowed;
};
static int voice(struct fake *f, unsigned v) {
    assert(v > 0 && v < 32 && (f->allowed & (1UL << v)));
    f->last_v = v;
    return !f->fail;
}
static int layers(void *ctx, unsigned bank, unsigned p, unsigned key,
                  unsigned vel, uint16_t out[ALI_MIDI_LAYERS]) {
    struct fake *f = ctx;
    unsigned i;
    assert(key < 128 && vel);
    f->bank = bank; f->program = p;
    for (i = 0; i < f->count; ++i) out[i] = (uint16_t)(i+10);
    return (int)f->count;
}
static int start(void *ctx, unsigned v, uint16_t r, unsigned k, unsigned vel,
                 const struct ali_midi_channel *c) {
    struct fake *f = ctx;
    assert(r >= 10 && k < 128 && vel && c->pan < 128);
    ++f->starts;
    return voice(f, v);
}
static int release(void *ctx, unsigned v) {
    struct fake *f = ctx;
    ++f->releases;
    return voice(f, v);
}
static int stop(void *ctx, unsigned v) {
    struct fake *f = ctx;
    ++f->stops;
    return voice(f, v);
}
static int ctrl(void *ctx, unsigned v, const struct ali_midi_channel *c) {
    struct fake *f = ctx;
    assert(c->bend <= 16383);
    ++f->controls;
    return voice(f, v);
}
int main(void) {
    const struct ali_midi_ops ops = {layers, start, release, stop, ctrl};
    struct ali_midi m;
    struct fake f = {0};
    unsigned i;
    f.allowed = (1UL << 1) | (1UL << 3);
    f.count = 2;
    ali_midi_init(&m, f.allowed | 1);
    assert(ali_midi_event(&m,&ops,&f,0xc0,12,0));
    assert(ali_midi_event(&m,&ops,&f,0x90,60,80));
    assert(f.starts == 2 && f.program == 12 && f.last_v == 3);
    assert(ali_midi_event(&m,&ops,&f,0xb0,64,127));
    assert(ali_midi_event(&m,&ops,&f,0x90,60,0));
    assert(!f.releases && m.voices[0].state == AM_SUSTAIN);
    assert(ali_midi_event(&m,&ops,&f,0xb0,64,0));
    assert(f.releases == 2 && ali_midi_reap(&m, 1));
    assert(!ali_midi_reap(&m, 1) && !ali_midi_reap(&m, 0));
    assert(ali_midi_event(&m,&ops,&f,0x99,35,100));
    assert(f.bank == 0x4000U && f.stops == 1);
    assert(ali_midi_event(&m,&ops,&f,0xe9,127,127));
    assert(f.controls == 2);
    assert(ali_midi_event(&m,&ops,&f,0xb9,120,0) && f.stops == 3);
    f.count = 3;
    assert(!ali_midi_event(&m,&ops,&f,0x99,35,100) && f.starts == 4);
    f.count = 1; f.allowed = UINT32_MAX & ~1U;
    ali_midi_init(&m, f.allowed);
    for (i = 0; i < ALI_MIDI_VOICES; ++i)
        assert(ali_midi_event(&m,&ops,&f,0x90,i,90));
    assert(f.last_v == 31);
    assert(ali_midi_event(&m,&ops,&f,0x80,12,0));
    assert(ali_midi_event(&m,&ops,&f,0x90,62,100) && f.last_v == 13);
    f.fail = 1;
    assert(!ali_midi_event(&m,&ops,&f,0xb0,120,0) && m.held);
    i = f.stops;
    assert(!ali_midi_event(&m,&ops,&f,0xb0,120,0) && f.stops == i);
    puts("ALi MIDI policy: pass");
    return 0;
}
