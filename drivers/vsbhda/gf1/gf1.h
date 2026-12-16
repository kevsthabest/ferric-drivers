#ifndef FERRIC_GF1_H
#define FERRIC_GF1_H

#include <stddef.h>
#include <stdint.h>

#define GF1_RAM_BYTES UINT32_C(0x100000)
#define GF1_VOICE_SELECT 0x102
#define GF1_REGISTER_SELECT 0x103
#define GF1_DATA_LOW 0x104
#define GF1_DATA_HIGH 0x105
#define GF1_DRAM_DATA 0x107

enum { GF1_DRAM_LOW = 0x43, GF1_DRAM_HIGH = 0x44, GF1_RESET = 0x4c };

struct gf1 {
    uint8_t *ram;
    uint32_t address;
    uint16_t data;
    uint8_t selected, latch, voice, reset;
};

/* Caller supplies dedicated 1 MiB sample RAM and serializes port calls.
 * No allocation, host I/O, DMA, or real IRQs in the model. */
int gf1_init(struct gf1 *dev, uint8_t *ram, size_t bytes);
/* Offsets relative to the guest base (e.g. 240h). Width is 1 or 2.
 * Return 0 for offsets/widths outside this model, leaving state/output intact. */
int gf1_write(struct gf1 *dev, unsigned offset, unsigned width, uint16_t value);
int gf1_read(struct gf1 *dev, unsigned offset, unsigned width, uint16_t *value);

#endif
