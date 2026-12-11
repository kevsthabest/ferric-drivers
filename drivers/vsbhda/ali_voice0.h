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
    /* Legacy I/O-only route's external idle check. The pre-enabled ED00
     * path checks the live hardware registers via read32 instead. */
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
    /* Set only after successful START. Lifecycle calls and IRQ dispatch
     * must be serialized by the loader. */
    uint8_t preenabled_shared, started;
};

/* Exactly ED00, read-only. Caller must establish ownership and independently
 * verify the route on both sides. This never grants playback. */
int ali_voice0_preroute_idle(int (*read32)(void *, uint16_t, uint32_t *), void *);
int ali_voice0_arm(void *);
int ali_voice0_quiet_retain(void *);
/* True only for a successfully acknowledged voice-0 event. Caller chains
 * unhandled IRQs; this helper never writes a PIC or sends an EOI. */
int ali_voice0_irq(void *);

#endif
