/* SPDX-License-Identifier: GPL-2.0-only */
#include "ali_voice0.h"

enum {
    START = 0x80, STOP = 0x84, AINT = 0x98, CIR = 0xa0, AINTEN = 0xa4,
    MISCINT = 0xb0, CSO = 0xe0, LBA = 0xe4, ESO_DELTA = 0xe8,
    FORMAT = 0xf0, EBUF1 = 0xf4, EBUF2 = 0xf8,
    ADDRESS_IRQ = 0x20, MISC_W1C = 0x8c00
};

static int complete(const struct ali_voice_adapter *a)
{
    return a && a->lease && a->io && a->io->live && a->io->engines_idle && a->io->irq_is_masked &&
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

int ali_voice0_arm(void *opaque)
{
    struct ali_voice_adapter *a = opaque;
    struct ali_lease checked = {0};
    uint16_t command, result;
    uint32_t ainten, cir, address, delta, misc;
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
        !read_voice(a, AINTEN, &ainten) || ainten != 0 ||
        a->io->engines_idle(a->context) != 1)
        return FERRIC_CLEAN_REFUSAL;
    /* The pre-routed DynaBook can arrive with I/O, memory and master on.
     * Do not manufacture an idle witness by clearing master. Require the
     * independent engines_idle callback above on either route. */
    preenabled = command == 7 && a->lease->grant.port == 0xed00;
    if ((!preenabled && (command & 7) != 1) ||
        (preenabled && (!read_voice(a, MISCINT, &misc) ||
                        misc == UINT32_MAX || (misc & (MISC_W1C | ADDRESS_IRQ)))))
        return FERRIC_CLEAN_REFUSAL;
    if (!ali_begin_arm(a->lease, a->fresh))
        return FERRIC_CLEAN_REFUSAL;

    /* From this point on, a failure may have mutated the controller.
     * Keep the handler and ring, including on ambiguous I/O completion. */
    a->preenabled_shared = preenabled;
    delta = ((uint32_t)a->rate * 4096UL + 24000) / 48000;
    if (!write_voice(a, STOP, 1) || !write_voice(a, AINT, 1) ||
        (!preenabled && !write_voice(a, MISCINT, MISC_W1C)) ||
        a->io->write8(a->context, a->lease->grant.port + CIR, 0) != 1 ||
        !write_voice(a, CSO, 0) || !write_voice(a, LBA, a->lease->ring.start) ||
        !write_voice(a, ESO_DELTA, ((a->lease->ring.bytes / 4 - 1) << 16) | delta) ||
        !write_voice(a, FORMAT, 0x8000f000) ||
        !write_voice(a, EBUF1, 0x30000000) || !write_voice(a, EBUF2, 0x30000000) ||
        !read_voice(a, LBA, &address) || address != a->lease->ring.start ||
        !read_voice(a, CIR, &cir) || (cir & 0x1f) != 0 ||
        !write_voice(a, CIR, cir | 0x3000) ||
        a->io->live(a->context, a->lease) != 1 || a->io->irq_is_masked(a->context) != 1 ||
        a->io->engines_idle(a->context) != 1 ||
        a->io->command(a->context, &result) != 1 || result != command ||
        (!preenabled && (a->io->write_command(a->context, command | 4) != 1 ||
                         a->io->command(a->context, &result) != 1 ||
                         result != (uint16_t)(command | 4))) ||
        !write_voice(a, AINTEN, 1) || !read_voice(a, AINTEN, &ainten) || ainten != 1 ||
        !write_voice(a, START, 1))
        return FERRIC_RETAIN;

    /* Loader still owns PIC unmask. Hardware audio is not proven until
     * the physical game run. No read of a write-only start command. */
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
