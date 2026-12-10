/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_ALI_VOICE0_PM_H
#define FERRIC_ALI_VOICE0_PM_H
#include "ali_voice0.h"

/* Watcom DOS port transport. Only a separately verified FD0B provider and a
 * guarded loader can supply these native ownership and command services. */
struct ali_voice_pm {
    void *owner;
    const struct ali_lease *lease;
    int (*prove_current)(void *, const struct ali_lease *);
    int (*engines_idle)(void *);
    int (*irq11_masked)(void *);
    int (*mask_irq11)(void *);
    int (*read_pci_command)(void *, uint16_t *);
    int (*write_pci_command)(void *, uint16_t);
};
extern const struct ali_voice_io ali_voice_pm_ops;
#endif
