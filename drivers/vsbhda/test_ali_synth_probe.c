/* SPDX-License-Identifier: GPL-2.0-only */
#include "ali_synth_probe.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

struct device {
    uint32_t running, timer, bank[2][7];
    unsigned voice, writes, fail;
    int admitted, stall;
};
static int admitted(void *c, const struct ali_synth_sample *s)
{
    (void)s;
    return ((struct device *)c)->admitted;
}
static int rd(void *c, uint16_t o, uint32_t *v)
{
    struct device *d = c;
    switch (o) {
    case 0x80: case 0x84: *v = d->running; break;
    case 0xa4: *v = 1; break;
    case 0x98: *v = 1; break; /* Existing voice-0 pending bit. */
    case 0xa0: *v = 0x3000 | d->voice; break;
    case 0xc8: *v = d->timer; if (!d->stall) ++d->timer; break;
    case 0xe4: case 0xe8: *v = d->bank[d->voice][(o - 0xe0) / 4]; break;
    default: assert(0); return 0;
    }
    return 1;
}
static int wr(void *c, uint16_t o, uint32_t v)
{
    struct device *d = c;
    if (o == 0x80 || o == 0x84) {
        assert(v == 2 && d->voice == 0);
        if (o == 0x80) d->running |= 2;
        else d->running &= ~2U;
    } else {
        assert(d->voice == 1);
        assert(o == 0xe0 || o == 0xe4 || o == 0xe8 ||
               o == 0xf0 || o == 0xf4 || o == 0xf8);
        d->bank[1][(o - 0xe0) / 4] = v;
    }
    return ++d->writes != d->fail; /* Failure can still mutate. */
}
static int select_voice(void *c, uint8_t v)
{
    struct device *d = c;
    assert(v <= 1);
    d->voice = v;
    return ++d->writes != d->fail;
}
static struct device fresh(void)
{
    struct device d = {0};
    d.admitted = 1;
    d.running = 1;
    return d;
}
int main(void)
{
    const struct ali_synth_ops io = {admitted, rd, wr, select_voice};
    const struct ali_synth_sample s = {0x200000, 512, 0x3fffffff, 0x100000, 4096};
    struct ali_synth_sample overlap = s, overflow = s;
    struct ali_synth_probe p = {0};
    struct device d = fresh();
    unsigned f, n;
    d.admitted = 0;
    assert(!ali_synth_start(&p, &io, &d, &s) && !d.writes);
    d.admitted = 1;
    overlap.start = s.pcm_start + s.pcm_bytes - 256;
    overflow.start = 0x3fffff00;
    assert(!ali_synth_start(&p, &io, &d, &overlap) && !d.writes);
    assert(!ali_synth_start(&p, &io, &d, &overflow) && !d.writes);
    d.running = 3;
    assert(!ali_synth_start(&p, &io, &d, &s) && !d.writes);
    d.running = 1;
    assert(ali_synth_start(&p, &io, &d, &s));
    n = d.writes;
    assert(p.state == ALI_SYNTH_PLAYING && d.voice == 0 && d.running == 3);
    assert(!ali_synth_start(&p, &io, &d, &s) && d.writes == n);
    d.timer = 0xfffffffeU; /* Counter wrap near the start value is conservative. */
    assert(!ali_synth_stop(&p, &io, &d) && p.state == ALI_SYNTH_HELD);
    assert(d.running == 1 && !ali_synth_stop(&p, &io, &d));
    for (f = 1; f <= n; f++) {
        p = (struct ali_synth_probe){0};
        d = fresh();
        d.fail = f;
        assert(!ali_synth_start(&p, &io, &d, &s));
        assert(p.state == ALI_SYNTH_HELD && d.voice == 0 && (d.running & 1));
        d.fail = 0;
        assert(ali_synth_stop(&p, &io, &d) && p.state == ALI_SYNTH_STOPPED);
        assert(d.running == 1 && d.voice == 0 && !d.bank[0][1]);
    }
    p = (struct ali_synth_probe){0};
    d = fresh();
    assert(ali_synth_start(&p, &io, &d, &s));
    d.stall = 1;
    assert(!ali_synth_stop(&p, &io, &d) && p.state == ALI_SYNTH_HELD);
    puts("ALi voice 1 transaction: pass");
    return 0;
}
