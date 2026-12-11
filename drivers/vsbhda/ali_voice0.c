/* SPDX-License-Identifier: GPL-2.0-only */
#include "ali_voice0.h"

enum {
    START = 0x80, STOP = 0x84, AINT = 0x98, CIR = 0xa0, AINTEN = 0xa4,
    MISCINT = 0xb0, STIMER = 0xc8, CSO = 0xe0, LBA = 0xe4, ESO_DELTA = 0xe8,
    FORMAT = 0xf0, EBUF1 = 0xf4, EBUF2 = 0xf8,
    ADDRESS_IRQ = 0x20, TIMER_TARGET = 0x8000, MISC_W1C = 0x8c00
};

static int complete(const struct ali_voice_adapter *a)
{
    return a && a->lease && a->io && a->io->live && a->io->irq_is_masked &&
        a->io->mask_irq && a->io->command && a->io->write_command &&
        a->io->read32 && a->io->write8 && a->io->write32;
}

static int write_voice(const struct ali_voice_adapter *a, uint16_t offset, uint32_t value)
{
    return a->io->write32(a->context, a->lease->grant.port + offset, value) == 1;
}

static int read_voice(const struct ali_voice_adapter *a, uint16_t offset, uint32_t *value)
{
    return a->io->read32(a->context, a->lease->grant.port + offset, value) == 1;
}

/* START and STOP are commands on write and the same 32-voice running
 * bitmap on read (illumos audiots.c, hardware notes). Read both: neither
 * issuing STOP nor seeing AINTEN=0 proves that voices have stopped. */
static int address_engines_quiet(int (*read32)(void *, uint16_t, uint32_t *), void *ctx,
                                 int allow_timer_target)
{
    uint32_t start, stop, pending, enabled, misc;
    const uint16_t base = 0xed00;
    return read32(ctx, base + START, &start) == 1 && start == 0 &&
        read32(ctx, base + AINT, &pending) == 1 && pending == 0 &&
        read32(ctx, base + AINTEN, &enabled) == 1 && enabled == 0 &&
        read32(ctx, base + MISCINT, &misc) == 1 && misc != UINT32_MAX &&
        (!(misc & 0x03008fffUL) || (allow_timer_target && misc == TIMER_TARGET)) &&
        read32(ctx, base + STOP, &stop) == 1 && stop == 0;
}

/* The sample timer separates observations; this is not PCI drain proof. */
static int observe_idle(int (*read32)(void *, uint16_t, uint32_t *), void *ctx,
                        int allow_timer_target)
{
    uint32_t first, next, step;
    unsigned poll;
    if (!read32 || !address_engines_quiet(read32, ctx, allow_timer_target) ||
        read32(ctx, 0xed00 + STIMER, &first) != 1 || first == UINT32_MAX)
        return 0;
    for (poll = 0; poll < 4096; ++poll) {
        if (read32(ctx, 0xed00 + STIMER, &next) != 1 || next == UINT32_MAX)
            return 0;
        step = next - first;
        if (step >= 0x80000000UL) /* backwards, not unsigned rollover */
            return 0;
        if (step >= 2)
            return address_engines_quiet(read32, ctx, allow_timer_target);
    }
    return 0;
}

int ali_voice0_preroute_idle(int (*read32)(void *, uint16_t, uint32_t *), void *ctx)
{
    return observe_idle(read32, ctx, 0);
}

static int idle_for_route(const struct ali_voice_adapter *a, int preenabled)
{
    uint16_t command;
    if (preenabled)
        return ali_voice0_preroute_idle(a->io->read32, a->context) &&
            a->io->live(a->context, a->lease) == 1 &&
            a->io->irq_is_masked(a->context) == 1 &&
            a->io->command(a->context, &command) == 1 && command == 7;
    return a->io->engines_idle && a->io->engines_idle(a->context) == 1;
}

int ali_voice0_arm(void *opaque)
{
    struct ali_voice_adapter *a = opaque;
    struct ali_lease checked = {0};
    uint16_t command, result;
    uint32_t ainten, cir, address, delta;
    int preenabled;

    /* Recompute whole-ring admission from the exact hardware-preserved
     * fields before accepting a possibly stale bound lease. */
    if (a && a->lease && a->lease->phase == ALI_ARMED)
        return FERRIC_RETAIN;
    if (!complete(a) || a->stop_attempted || a->lease->phase != ALI_BOUND ||
        !ali_bind(&checked, &a->lease->grant, &a->lease->ring) ||
        a->rate < 4000 || a->rate > 48000 ||
        a->io->live(a->context, a->lease) != 1 || a->io->irq_is_masked(a->context) != 1 ||
        a->io->command(a->context, &command) != 1 ||
        !read_voice(a, AINTEN, &ainten) || ainten != 0)
        return FERRIC_CLEAN_REFUSAL;
    preenabled = command == 7 && a->lease->grant.port == 0xed00;
    if ((!preenabled && (command & 7) != 1) ||
        !idle_for_route(a, preenabled))
        return FERRIC_CLEAN_REFUSAL;
    if (!ali_begin_arm(a->lease, a->fresh))
        return FERRIC_CLEAN_REFUSAL;

    /* From this point on, a failure may have mutated the controller.
     * Keep the handler and ring, including on ambiguous I/O completion. */
    a->preenabled_shared = preenabled;
    delta = ((uint32_t)a->rate * 4096UL + 24000) / 48000;
    if ((!preenabled && (!write_voice(a, STOP, 1) || !write_voice(a, AINT, 1) ||
                         !write_voice(a, MISCINT, MISC_W1C))) ||
        a->io->write8(a->context, a->lease->grant.port + CIR, 0) != 1 ||
        !write_voice(a, CSO, 0) || !write_voice(a, LBA, a->lease->ring.start) ||
        !write_voice(a, ESO_DELTA, ((a->lease->ring.bytes / 4 - 1) << 16) | delta) ||
        !write_voice(a, FORMAT, 0x8000f000) ||
        !write_voice(a, EBUF1, 0x30000000) || !write_voice(a, EBUF2, 0x30000000) ||
        !read_voice(a, LBA, &address) || address != a->lease->ring.start ||
        !read_voice(a, CIR, &cir) || (cir & 0x1f) != 0 ||
        !write_voice(a, CIR, cir | 0x3000) ||
        a->io->live(a->context, a->lease) != 1 || a->io->irq_is_masked(a->context) != 1 ||
        a->io->command(a->context, &result) != 1 || result != command ||
        !idle_for_route(a, preenabled) ||
        (!preenabled && (a->io->write_command(a->context, command | 4) != 1 ||
                         a->io->command(a->context, &result) != 1 ||
                         result != (uint16_t)(command | 4))) ||
        !write_voice(a, AINTEN, 1) || !read_voice(a, AINTEN, &ainten) || ainten != 1 ||
        !write_voice(a, START, 1))
        return FERRIC_RETAIN;

    /* Loader still owns PIC unmask. Hardware audio is not proven until
     * the physical game run. */
    a->started = 1;
    return FERRIC_STARTED;
}

int ali_voice0_quiet_retain(void *opaque)
{
    struct ali_voice_adapter *a = opaque;
    uint16_t command, result;
    uint32_t ainten;
    if (!complete(a) || a->lease->phase != ALI_ARMED || a->stop_attempted)
        return 0;
    a->stop_attempted = 1;
    a->started = 0;
    if (a->preenabled_shared) {
        /* Do not mask a shared PIC line or change firmware's PCI command.
         * This is local-voice shutdown only and never releases the ring. */
        if (a->io->live(a->context, a->lease) == 1 &&
            a->io->command(a->context, &command) == 1 && command == 7 &&
            read_voice(a, AINTEN, &ainten) && (ainten & ~1UL) == 0 &&
            write_voice(a, AINTEN, 0) && write_voice(a, STOP, 1) &&
            write_voice(a, AINT, 1) && read_voice(a, AINTEN, &ainten) &&
            ainten == 0)
            a->quiet_readback = 1;
        return 0;
    }
    if (a->io->live(a->context, a->lease) != 1 ||
        a->io->mask_irq(a->context) != 1 || a->io->irq_is_masked(a->context) != 1 ||
        a->io->command(a->context, &command) != 1 || ((command & 7) != 5 && (command & 7) != 1) ||
        !write_voice(a, AINTEN, 0) || !write_voice(a, STOP, 1) ||
        !write_voice(a, AINT, 1) || !write_voice(a, MISCINT, 0x8c00) ||
        a->io->write_command(a->context, command & (uint16_t)~4U) != 1 ||
        a->io->command(a->context, &result) != 1 || result != (uint16_t)(command & ~4U) ||
        !read_voice(a, AINTEN, &ainten) || ainten != 0 ||
        a->io->irq_is_masked(a->context) != 1)
        return 0;
    a->quiet_readback = 1;
    /* Disabled interrupt, STOP issued and master off is not a drain
     * witness. Return a veto even if every readback matches. */
    return 0;
}

int ali_voice0_irq(void *opaque)
{
    struct ali_voice_adapter *a = opaque;
    uint32_t misc, pending;
    if (!a || !a->started || a->stop_attempted || !a->lease ||
        a->lease->phase != ALI_ARMED || !a->io || !a->io->read32 || !a->io->write32 ||
        !read_voice(a, MISCINT, &misc) || misc == UINT32_MAX || !(misc & ADDRESS_IRQ) ||
        !read_voice(a, AINT, &pending) || pending == UINT32_MAX || !(pending & 1))
        return 0;
    /* AINT is W1C. Never echo the pending bitmap or clear MISCINT here. */
    return write_voice(a, AINT, 1);
}
