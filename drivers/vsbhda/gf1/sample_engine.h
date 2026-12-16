/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_GF1_SAMPLE_ENGINE_H
#define FERRIC_GF1_SAMPLE_ENGINE_H
#include "gf1.h"

#define GF1_UPLOAD_SLICE 256u
#define GF1_RENDER_SLICE 128u

struct gf1_sample_engine {
    struct gf1 *dev;
    uint32_t dest, copied, bytes;
    uint32_t first, end, cursor, fraction, step, gain_q16, volume32, ramp_target;
    int32_t ramp_delta;
    uint8_t active, complete, playing, loop, pan;
};

/* Virtual DMA reader: accepts the next byte at offset, or reports no data.
 * The caller owns guest DMA count/address translation; no host DMA or IRQ. */
typedef int (*gf1_dma_read_byte)(void *context, uint32_t offset, uint8_t *value);

void gf1_sample_init(struct gf1_sample_engine *, struct gf1 *);
int gf1_upload_begin(struct gf1_sample_engine *, uint32_t dest, uint32_t bytes);
unsigned gf1_upload_pump(struct gf1_sample_engine *, unsigned budget,
                         gf1_dma_read_byte, void *);
int gf1_upload_take_complete(struct gf1_sample_engine *);

/* One signed 8-bit voice, exclusive end, optional whole-window loop.
 * step is 16.16 source samples per output frame; pan 0=left, 15=right.
 * Standalone renderer mixes into existing interleaved signed stereo PCM. */
int gf1_sample_start(struct gf1_sample_engine *, uint32_t first, uint32_t end,
                     uint32_t step, unsigned pan, int loop);
/* GF1 direct 4.8 logarithmic current-volume value, in register position. */
void gf1_sample_direct_gain(struct gf1_sample_engine *, uint16_t);
/* One-shot envelope, no looping/ramp IRQ. */
void gf1_sample_ramp(struct gf1_sample_engine *, uint8_t, uint8_t, uint8_t,
                     unsigned, int);
unsigned gf1_sample_mix(struct gf1_sample_engine *, int16_t *, unsigned frames);
#endif
