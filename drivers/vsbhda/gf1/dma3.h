/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_GF1_DMA3_H
#define FERRIC_GF1_DMA3_H
#include "register_engine.h"

enum { GF1_DMA_CHANNEL=3, GF1_VIRTUAL_IRQ=7 };
/* Read one byte of checked guest memory. This API never accesses host DMA. */
typedef int (*gf1_guest_read)(void *, uint32_t, uint8_t *);
struct gf1_dma3 {
    struct gf1_register_engine gf1;
    gf1_guest_read read_memory;
    void *memory;
    uint16_t address, count;
    uint32_t remaining;
    uint8_t page, mode, masked, upper, seen, irq_in_service, irq_delivered;
};
void gf1_dma3_init(struct gf1_dma3 *, struct gf1_guest *, gf1_guest_read, void *);
/* Handle scalar byte I/O for the private 8237 channel-3 fixture. Return zero
 * for all unrelated ports/commands. Not a system-wide PIC or DMA owner. */
int gf1_dma3_port(struct gf1_dma3 *, unsigned port, int write, uint8_t *);
int gf1_dma3_gf1(struct gf1_dma3 *, unsigned port, unsigned width, int write, uint16_t *);
unsigned gf1_dma3_pump(struct gf1_dma3 *, unsigned budget);
int gf1_dma3_take_irq(struct gf1_dma3 *, uint8_t master_mask, int enabled);
int gf1_dma3_eoi(struct gf1_dma3 *, unsigned irq);
#endif
