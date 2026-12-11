/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include "ali_voice0.h"

struct fixture {
    uint32_t regs[64];
    unsigned writes, master_at, start_at, fail_at, pci_writes, masks;
    uint32_t last_aint_write, timer, timer_step;
    unsigned timer_reads, reread_running, refuse_read_offset;
    unsigned stop_writes, misc_writes, lose_route_at;
    unsigned live_checks, idle_checks, fail_idle_at;
    uint16_t command;
    int route_ok, masked, bad_lba, bad_master;
};

static int live(void *p, const struct ali_lease *l)
{
    struct fixture *f = p;
    ++f->live_checks;
    return f->route_ok && f->live_checks != f->lose_route_at && l->grant.port == 0xed00;
}

static int idle(void *p)
{
    struct fixture *f = p;
    return ++f->idle_checks != f->fail_idle_at;
}

static int masked(void *p) { return ((struct fixture *)p)->masked; }
static int mask(void *p) { struct fixture *f = p; ++f->masks; f->masked = 1; return 1; }

static int command(void *p, uint16_t *x)
{
    struct fixture *f = p;
    *x = f->command;
    return 1;
}

static int write_command(void *p, uint16_t x)
{
    struct fixture *f = p;
    if (++f->writes == f->fail_at) return 0;
    ++f->pci_writes;
    if (x & 4) {
        f->master_at = f->writes;
        assert(f->masked && f->regs[0xe4 / 4] == 0x100000);
    }
    if (!f->bad_master)
        f->command = x;
    return 1;
}

static int read32(void *p, uint16_t off, uint32_t *x)
{
    struct fixture *f = p;
    assert(off >= 0xed00 && off <= 0xedfc && !(off & 3));
    off -= 0xed00;
    if (off == f->refuse_read_offset)
        return 0;
    if (off == 0xc8) {
        assert(f->command == 7);
        ++f->timer_reads;
        *x = f->timer;
        f->timer += f->timer_step;
        return 1;
    }
    if (off == 0x80 || off == 0x84)
        assert(f->command == 7);
    if (off == 0x84 && f->reread_running && f->timer_reads >= f->reread_running) {
        *x = 0x80000000UL; /* voice 31 became active after an initially quiet sample */
        return 1;
    }
    *x = f->regs[off / 4] + (off == 0xe4 && f->bad_lba);
    return 1;
}

static int write32(void *p, uint16_t off, uint32_t x)
{
    struct fixture *f = p;
    assert(off >= 0xed00 && off <= 0xedfc && !(off & 3));
    off -= 0xed00;
    if (++f->writes == f->fail_at) return 0;
    if (off == 0x80) {
        assert(f->command & 4);
        assert(f->regs[0xa4 / 4] == 1);
        f->start_at = f->writes;
    }
    if (off == 0x84) ++f->stop_writes;
    if (off == 0xb0) ++f->misc_writes;
    if (off == 0x98) {
        f->last_aint_write = x;
        f->regs[off / 4] &= ~x;
    } else {
        f->regs[off / 4] = x;
    }
    return 1;
}

static int write8(void *p, uint16_t off, uint8_t x)
{
    assert(off == 0xeda0 && x == 0);
    return write32(p, off, x);
}

static const struct ali_voice_io ops = {
    live, idle, masked, mask, command, write_command, read32, write8, write32
};

static const struct ali_grant ticket = {
    1, 0x545110b9UL, 0xed00, 6U << 3, 1, 11, 0, ALI_PLAYBACK
};
static const struct ali_ring ring = {0x100000, 4096, 2048, 0x3fffffff, 1, 1};

static void reset(struct fixture *f, struct ali_lease *l, struct ali_voice_adapter *a)
{
    *f = (struct fixture){0};
    *l = (struct ali_lease){0};
    assert(ali_bind(l, &ticket, &ring));
    f->command = 1;
    f->timer_step = 1;
    f->masked = 1;
    f->route_ok = 1;
    *a = (struct ali_voice_adapter){&ops, f, l, &ticket, 48000, 0, 0, 0, 0};
}

static void check_prerouted_idle(void)
{
    static const unsigned quiet_regs[] = {0x80, 0x84, 0x98, 0xa4, 0xb0};
    struct fixture f;
    struct ali_lease l;
    struct ali_voice_adapter a;
    struct ali_voice_io no_legacy_idle = ops;
    unsigned i;
    for (i = 0; i < sizeof quiet_regs / sizeof quiet_regs[0]; ++i) {
        reset(&f, &l, &a);
        f.command = 7;
        f.regs[quiet_regs[i] / 4] = quiet_regs[i] == 0xb0 ? 4 : 0x80000000UL;
        assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL);
        assert(!f.writes && l.phase == ALI_BOUND);
        reset(&f, &l, &a);
        f.command = 7;
        f.refuse_read_offset = quiet_regs[i];
        assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    }
    reset(&f, &l, &a);
    f.command = 7;
    f.timer_step = 0;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes && f.timer_reads == 4097);
    reset(&f, &l, &a);
    f.command = 7;
    f.timer = 120;
    f.timer_step = UINT32_MAX;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes && f.timer_reads == 2);
    reset(&f, &l, &a);
    f.command = 7;
    f.timer = UINT32_MAX;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.command = 7;
    f.refuse_read_offset = 0xc8;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.command = 7;
    f.reread_running = 3;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.command = 7;
    f.lose_route_at = 2;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.command = 7;
    f.reread_running = 6;
    assert(ali_voice0_arm(&a) == FERRIC_RETAIN && !f.start_at && !f.regs[0xa4 / 4]);
    assert(!f.pci_writes && !f.masks && !ali_can_release_resources(&l));

    reset(&f, &l, &a);
    f.command = 7;
    f.timer = UINT32_MAX - 1;
    f.timer_step = 2; /* Natural 32-bit rollover; both samples are readable. */
    no_legacy_idle.engines_idle = 0;
    a.io = &no_legacy_idle;
    assert(ali_voice0_arm(&a) == FERRIC_STARTED && f.timer_reads == 4);
    assert(!f.idle_checks && !f.stop_writes && !f.pci_writes && !f.misc_writes);
}

int main(void)
{
    struct fixture f;
    struct ali_lease l;
    struct ali_voice_adapter a;
    unsigned i, count;
    check_prerouted_idle();
    reset(&f, &l, &a);
    assert(ali_voice0_arm(&a) == FERRIC_STARTED);
    assert(f.command == 5 && f.master_at < f.start_at && f.start_at == f.writes);
    assert(f.regs[0xe8 / 4] == 0x03ff1000 && l.phase == ALI_ARMED);
    count = f.writes;
    assert(ali_voice0_arm(&a) == FERRIC_RETAIN && f.writes == count);
    assert(!ali_voice0_quiet_retain(&a) && a.quiet_readback && f.command == 1);
    assert(!ali_can_release_resources(&l) && l.phase == ALI_ARMED);
    i = f.writes;
    assert(!ali_voice0_quiet_retain(&a) && f.writes == i);

    for (i = 1; i <= count; ++i) {
        reset(&f, &l, &a);
        f.fail_at = i;
        assert(ali_voice0_arm(&a) == FERRIC_RETAIN && l.phase == ALI_ARMED);
        assert(!f.start_at && f.writes == i);
    }
    reset(&f, &l, &a);
    f.fail_idle_at = 1;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.fail_idle_at = 2;
    assert(ali_voice0_arm(&a) == FERRIC_RETAIN && !f.master_at);
    reset(&f, &l, &a);
    f.bad_lba = 1;
    assert(ali_voice0_arm(&a) == FERRIC_RETAIN && !f.master_at);
    reset(&f, &l, &a);
    f.bad_master = 1;
    assert(ali_voice0_arm(&a) == FERRIC_RETAIN && !f.start_at);

    reset(&f, &l, &a);
    l.ring.irq_handler_ready = 0;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.masked = 0;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    f.route_ok = 0;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);
    reset(&f, &l, &a);
    a.fresh = 0;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && !f.writes);

    reset(&f, &l, &a);
    assert(ali_voice0_arm(&a) == FERRIC_STARTED);
    f.fail_at = f.writes + 2;
    assert(!ali_voice0_quiet_retain(&a) && !a.quiet_readback && a.stop_attempted);
    assert(!ali_can_release_resources(&l));
    reset(&f, &l, &a);
    f.command = 7;
    f.regs[0xb0 / 4] = 0x20;
    assert(ali_voice0_arm(&a) == FERRIC_CLEAN_REFUSAL && f.writes == 0);
    reset(&f, &l, &a);
    f.command = 7;
    assert(!ali_voice0_irq(&a) && !f.writes);
    assert(ali_voice0_arm(&a) == FERRIC_STARTED && f.command == 7 && !f.pci_writes);
    count = f.writes;
    f.regs[0xb0 / 4] = 0x8000; /* Other event; not owned by voice 0. */
    f.regs[0x98 / 4] = 1;
    assert(!ali_voice0_irq(&a) && f.writes == count);
    f.regs[0xb0 / 4] = 0x8020;
    f.regs[0x98 / 4] = 4;
    assert(!ali_voice0_irq(&a) && f.writes == count);
    f.regs[0x98 / 4] = UINT32_MAX;
    assert(!ali_voice0_irq(&a) && f.writes == count);
    f.regs[0x98 / 4] = 5; /* Acknowledge voice 0 and leave voice 2. */
    assert(ali_voice0_irq(&a));
    assert(f.last_aint_write == 1 && f.regs[0x98 / 4] == 4 && f.regs[0xb0 / 4] == 0x8020);
    f.regs[0x98 / 4] = 1;
    f.fail_at = f.writes + 1;
    assert(!ali_voice0_irq(&a) && f.regs[0x98 / 4] == 1);
    f.fail_at = 0;
    f.masked = 0;
    assert(!ali_voice0_quiet_retain(&a) && a.quiet_readback);
    assert(!f.masked && !f.masks && !f.pci_writes && f.command == 7);
    assert(!ali_can_release_resources(&l) && !ali_voice0_irq(&a));
    return 0;
}
