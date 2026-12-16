/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_MPU401_GUEST_BUS_H
#define FERRIC_MPU401_GUEST_BUS_H

#include "intelligent.h"

enum {
    MPU401_GUEST_IRQ = 9,
    MPU401_GUEST_INT = 0x71,
    MPU401_EOI_MASTER = 1,
    MPU401_EOI_SLAVE = 2
};

/* Pure guest-side adapter. The caller serializes access, owns the DOS
 * trap and clock, and never forwards these virtual EOIs to real PICs.
 * After init, mutate the core exclusively through the bus API. */
struct mpu401_bus {
    struct mpu401 core;
    uint16_t port;
    uint8_t irq_pending, eoi_remaining;
};

void mpu401_bus_init(struct mpu401_bus *bus, uint16_t base,
                     mpu401_sink sink, void *context);
/* Return 1 if this device owns the port. Writes are always consumed if
 * owned (including a command refused by the protocol core). */
int mpu401_bus_read(struct mpu401_bus *bus, uint16_t port, uint8_t *value);
int mpu401_bus_write(struct mpu401_bus *bus, uint16_t port, uint8_t value);
unsigned mpu401_bus_advance_us(struct mpu401_bus *bus, uint32_t elapsed_us);

/* Call only at a safe guest interrupt-delivery boundary. imr arguments
 * are guest PIC mask snapshots, not physical in/out operations. Returns
 * true once per pending edge, after admitting simulated IRQ9. */
int mpu401_bus_take_irq(struct mpu401_bus *bus, uint8_t master_imr,
                       uint8_t slave_imr, int guest_interruptible);
/* Call for a matching guest EOI only (slave IRQ1 or master cascade IRQ2).
 * Returns true if consumed, false for unrelated or duplicate EOIs.
 * A guest EOI does not consume any MPU response byte. */
int mpu401_bus_eoi(struct mpu401_bus *bus, unsigned pic);

#endif
