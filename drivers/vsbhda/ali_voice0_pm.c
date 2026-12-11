/* SPDX-License-Identifier: GPL-2.0-only */
#include <conio.h>
#include "ali_voice0_pm.h"

static int live(void *opaque, const struct ali_lease *lease)
{
    struct ali_voice_pm *p = opaque;
    return p && lease && p->lease == lease && p->prove_current &&
        p->prove_current(p->owner, lease) == 1;
}

static int idle(void *opaque)
{
    struct ali_voice_pm *p = opaque;
    return p && p->engines_idle && p->engines_idle(p->owner) == 1;
}

static int masked(void *opaque)
{
    struct ali_voice_pm *p = opaque;
    return p && p->irq11_masked && p->irq11_masked(p->owner) == 1;
}

static int mask(void *opaque)
{
    struct ali_voice_pm *p = opaque;
    return p && p->mask_irq11 && p->mask_irq11(p->owner) == 1;
}

static int command(void *opaque, uint16_t *value)
{
    struct ali_voice_pm *p = opaque;
    return p && p->read_pci_command && p->read_pci_command(p->owner, value) == 1;
}

static int write_command(void *opaque, uint16_t value)
{
    struct ali_voice_pm *p = opaque;
    uint16_t prior;
    if (!p || !p->write_pci_command || !command(p, &prior) ||
        ((prior ^ value) & (uint16_t)~4U) != 0)
        return 0;
    return p->write_pci_command(p->owner, value) == 1;
}

static int offset(void *opaque, uint16_t port)
{
    struct ali_voice_pm *p = opaque;
    unsigned base;
    if (!p || !p->lease || !ali_exact_grant(&p->lease->grant) ||
        (p->lease->phase != ALI_BOUND && p->lease->phase != ALI_ARMED))
        return -1;
    base = p->lease->grant.port;
    if ((unsigned)port < base || (unsigned)port - base > 0xff)
        return -1;
    return (int)((unsigned)port - base);
}

static int read32(void *opaque, uint16_t port, uint32_t *value)
{
    switch (offset(opaque, port)) {
    /* Running bitmap aliases and sample timer for the ED00 admission
     * check, plus pending and status for the shared IRQ handler. */
    case 0x80: case 0x84: case 0xc8:
        if (port < 0xed00 || port > 0xedff) return 0;
        /* fall through */
    case 0x98: case 0xa0: case 0xa4: case 0xb0: case 0xe4:
        *value = inpd(port);
        return 1;
    }
    return 0;
}

static int write8(void *opaque, uint16_t port, uint8_t value)
{
    if (offset(opaque, port) != 0xa0 || value != 0)
        return 0;
    outp(port, value);
    return 1;
}

static int write32(void *opaque, uint16_t port, uint32_t value)
{
    struct ali_voice_pm *p = opaque;
    if (!p || !p->lease || p->lease->phase != ALI_ARMED)
        return 0;
    switch (offset(opaque, port)) {
    case 0x80: case 0x84: case 0x98:
        if (value != 1) return 0;
        break;
    case 0xa4:
        if (value > 1) return 0;
        break;
    case 0xe4:
        if (value != p->lease->ring.start) return 0;
        break;
    case 0xa0: case 0xb0: case 0xe0: case 0xe8: case 0xf0: case 0xf4: case 0xf8:
        break;
    default:
        return 0;
    }
    outpd(port, value);
    return 1;
}

const struct ali_voice_io ali_voice_pm_ops = {
    live, idle, masked, mask, command, write_command, read32, write8, write32
};
