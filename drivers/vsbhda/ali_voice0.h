/* SPDX-License-Identifier: GPL-2.0-only
 * Standalone ALi voice 0 launch and quiet/retain path. No unload authority. */
#ifndef FERRIC_ALI_VOICE0_H
#define FERRIC_ALI_VOICE0_H
#include "alilease.h"
#include "ferric_loader_gate.h"

struct ali_voice_io {
    /* Trusted caller: exact broker ownership, live endpoint/route identity,
     * same installed ISR, same pinned ring. No writes in this check. */
    int (*live)(void *, const struct ali_lease *);
    /* Prove no voice is still fetching; STOP or AINTEN alone is not proof. */
    int (*engines_idle)(void *);
    int (*irq_is_masked)(void *);
    int (*mask_irq)(void *);
    /* These callbacks implement a 16-bit PCI command read/write. Never
     * write adjacent status bits back to the endpoint. */
    int (*command)(void *, uint16_t *);
    int (*write_command)(void *, uint16_t);
    int (*read32)(void *, uint16_t, uint32_t *);
    int (*write8)(void *, uint16_t, uint8_t);
    int (*write32)(void *, uint16_t, uint32_t);
};

struct ali_voice_adapter {
    const struct ali_voice_io *io;
    void *context;
    struct ali_lease *lease;
    const struct ali_grant *fresh;
    unsigned rate;
    uint8_t stop_attempted, quiet_readback;
};

int ali_voice0_arm(void *);
int ali_voice0_quiet_retain(void *);

#endif
