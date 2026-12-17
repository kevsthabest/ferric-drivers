/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_GF1_REGISTER_ENGINE_H
#define FERRIC_GF1_REGISTER_ENGINE_H
#include "guest.h"
#include "sample_engine.h"

struct gf1_register_engine {
    struct gf1_guest *guest;
    struct gf1_sample_engine sample;
    gf1_dma_read_byte read_byte;
    void *source;
    uint32_t count, first, end, current;
    uint16_t dma_address, frequency, volume;
    uint8_t dma_control, wave_control, pan, terminal, active_voices, voice_index;
    uint8_t ramp_first, ramp_last, ramp_rate;
};
void gf1_register_engine_init(struct gf1_register_engine *, struct gf1_guest *,
                              gf1_dma_read_byte, void *, uint32_t source_bytes);
int gf1_register_access(struct gf1_register_engine *, unsigned port, unsigned width,
                        int write, uint16_t *);
void gf1_register_set_voice_count(struct gf1_register_engine *, unsigned);
enum { GF1_PIO_MAX_EXTRA = 31 };
void gf1_pio_init(struct gf1_register_engine *, unsigned, struct gf1_guest *);
int gf1_pio_access(struct gf1_register_engine *, struct gf1_register_engine *,
                   unsigned extra_count, unsigned port, unsigned width,
                   int write, uint16_t *);
unsigned gf1_pio_mix(struct gf1_register_engine *, struct gf1_register_engine *,
                     unsigned extra_count, int16_t *, unsigned frames);
void gf1_pio_voice1_init(struct gf1_register_engine *, struct gf1_guest *);
int gf1_pio_pair_access(struct gf1_register_engine *, struct gf1_register_engine *,
                        unsigned, unsigned, int, uint16_t *);
unsigned gf1_pio_pair_mix(struct gf1_register_engine *, struct gf1_register_engine *,
                          int16_t *, unsigned);
unsigned gf1_register_pump(struct gf1_register_engine *, unsigned budget);
#endif
