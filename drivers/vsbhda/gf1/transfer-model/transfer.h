/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_GF1_TRANSFER_MODEL_H
#define FERRIC_GF1_TRANSFER_MODEL_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* Host fixture only. No DOS pointers, port I/O, IRQ or production wiring.
 * The caller owns the declared conventional-memory window and GF1 RAM,
 * serializes all calls, and never mutates the source window during transfer.
 * read() accepts only an offset within that fixture window. */
#define GF1T_WINDOW_MIN UINT32_C(0x5000)
#define GF1T_WINDOW_END UINT32_C(0xa0000)
#define GF1T_DRAM_MAX UINT32_C(0x100000)
#define GF1T_SLICE 256u

struct gf1t_program {
    uint32_t generation; /* strictly increasing; wrap requires a new fixture */
    uint8_t page;
    uint16_t address, count_minus_one, dram_paragraph;
    uint8_t mode, control;
    bool programmed, masked;
};

typedef bool (*gf1t_read)(void *, uint32_t, uint8_t *);
struct gf1t_fixture {
    uint32_t window_base, window_bytes;
    uint8_t *dram;
    uint32_t dram_bytes;
    gf1t_read read;
    void *context;
};

enum gf1t_state { GF1T_IDLE, GF1T_ACTIVE, GF1T_DONE, GF1T_CANCELED, GF1T_READ_ERROR };
struct gf1t_transfer {
    struct gf1t_fixture fixture;
    uint32_t generation, source_offset, dest, length, copied;
    uint8_t xor_mask;
    enum gf1t_state state;
};

static inline bool gf1t_init(struct gf1t_transfer *t, struct gf1t_fixture f)
{
    if (!t || !f.read || !f.dram || f.window_base < GF1T_WINDOW_MIN ||
        f.window_base >= GF1T_WINDOW_END || !f.window_bytes ||
        f.window_bytes > GF1T_WINDOW_END - f.window_base ||
        !f.dram_bytes || f.dram_bytes > GF1T_DRAM_MAX)
        return false;
    t->fixture = f;
    t->generation = t->source_offset = t->dest = t->length = t->copied = 0;
    t->xor_mask = 0;
    t->state = GF1T_IDLE;
    return true;
}

static inline bool gf1t_begin(struct gf1t_transfer *t, struct gf1t_program p)
{
    uint32_t source = (uint32_t)p.page << 16 | p.address;
    uint32_t bytes = (uint32_t)p.count_minus_one + 1;
    uint32_t dest = (uint32_t)p.dram_paragraph << 4;
    uint32_t offset;
    /* 8237 raw mode: channel 3, memory-to-device, incrementing single,
     * no auto-init. GF1: start, optional TC-IRQ flag and 8-bit sign flip.
     * This model exposes polling TC only, regardless of the IRQ flag. */
    if (!t || !t->fixture.read || !t->fixture.dram ||
        t->state == GF1T_ACTIVE || t->state == GF1T_DONE ||
        !p.programmed || p.masked || p.generation <= t->generation ||
        p.mode != 0x4b || !(p.control & 1u) || (p.control & ~0xa1u) ||
        bytes > UINT32_C(0x10000) - p.address ||
        source < t->fixture.window_base || dest >= t->fixture.dram_bytes ||
        bytes > t->fixture.dram_bytes - dest)
        return false;
    offset = source - t->fixture.window_base;
    if (offset >= t->fixture.window_bytes || bytes > t->fixture.window_bytes - offset)
        return false;
    t->generation = p.generation;
    t->source_offset = offset;
    t->dest = dest;
    t->length = bytes;
    t->copied = 0;
    t->xor_mask = p.control & 0x80u;
    t->state = GF1T_ACTIVE;
    return true;
}

static inline unsigned gf1t_pump(struct gf1t_transfer *t, uint32_t generation,
                                  bool masked, bool stop, unsigned budget)
{
    unsigned n = 0;
    if (!t || t->state != GF1T_ACTIVE)
        return 0;
    if (stop || generation != t->generation) {
        t->state = GF1T_CANCELED;
        return 0;
    }
    if (masked)
        return 0;
    if (budget > GF1T_SLICE)
        budget = GF1T_SLICE;
    while (n < budget && t->copied < t->length) {
        uint8_t byte;
        if (!t->fixture.read(t->fixture.context, t->source_offset + t->copied, &byte)) {
            t->state = GF1T_READ_ERROR; /* prior successful prefix remains */
            break;
        }
        t->fixture.dram[t->dest + t->copied] = byte ^ t->xor_mask;
        ++t->copied;
        ++n;
    }
    if (t->copied == t->length)
        t->state = GF1T_DONE;
    return n;
}

static inline bool gf1t_take_tc(struct gf1t_transfer *t, uint32_t generation)
{
    if (!t || t->state != GF1T_DONE || generation != t->generation)
        return false;
    t->state = GF1T_IDLE;
    return true;
}
#endif
