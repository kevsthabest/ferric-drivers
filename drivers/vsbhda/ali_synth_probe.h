/* SPDX-License-Identifier: GPL-2.0-only
 * Experimental one-note M5451 register transaction. No live DOS caller.
 * The caller must serialize selector use and own BOTH voices through the
 * broker; the current single-voice grant is not sufficient.
 */
#ifndef FERRIC_ALI_SYNTH_PROBE_H
#define FERRIC_ALI_SYNTH_PROBE_H
#include <stdint.h>

enum ali_synth_state {
    ALI_SYNTH_FRESH, ALI_SYNTH_HELD, ALI_SYNTH_PLAYING, ALI_SYNTH_STOPPED
};
struct ali_synth_sample {
    uint32_t start, bytes, routed_last; /* Separate locked, immutable PCM16. */
    uint32_t pcm_start, pcm_bytes;      /* Existing voice-0 DMA range. */
};
struct ali_synth_ops {
    /* Read-only proof: extended ownership, sample residency and mapping,
     * route still valid, and exclusive selector access until return. */
    int (*admitted)(void *, const struct ali_synth_sample *);
    int (*read32)(void *, uint16_t offset, uint32_t *);
    int (*write32)(void *, uint16_t offset, uint32_t);
    int (*select)(void *, uint8_t); /* Low byte of CIR only. */
};
struct ali_synth_probe {
    enum ali_synth_state state;
    uint8_t stop_attempted;
    struct ali_synth_sample sample;
};

/* Deliberately narrow: one 256-frame 48 kHz mono signed 16-bit loop.
 * Change neither the existing PCM rate nor the IRQ mask. */
static int ali_synth_sample_ok(const struct ali_synth_sample *s)
{
    return s && s->bytes == 512 && !(s->start & 3) && s->start >= 0x1000 &&
        s->routed_last <= 0x3fffffffUL && s->start <= s->routed_last &&
        s->bytes - 1 <= s->routed_last - s->start &&
        s->pcm_bytes && s->pcm_start <= s->routed_last &&
        s->pcm_bytes - 1 <= s->routed_last - s->pcm_start &&
        (s->start + s->bytes <= s->pcm_start ||
         s->pcm_start + s->pcm_bytes <= s->start);
}
static int ali_synth_check(const struct ali_synth_ops *io, void *ctx,
                           const struct ali_synth_sample *s)
{
    return io && io->admitted && io->read32 && io->write32 && io->select &&
        ali_synth_sample_ok(s) && io->admitted(ctx, s) == 1;
}
static int ali_synth_eq(const struct ali_synth_ops *io, void *ctx,
                        uint16_t off, uint32_t mask, uint32_t value)
{
    uint32_t v;
    return io->read32(ctx, off, &v) == 1 && v != UINT32_MAX &&
           (v & mask) == value;
}
static int ali_synth_running(const struct ali_synth_ops *io, void *ctx,
                             uint32_t running)
{
    return ali_synth_eq(io, ctx, 0x80, UINT32_MAX, running) &&
           ali_synth_eq(io, ctx, 0x84, UINT32_MAX, running) &&
           ali_synth_eq(io, ctx, 0xa4, UINT32_MAX, 1);
}
/* Program voice 1 only and restore voice 0's bank before issuing START.
 * 0xb format nibble = signed 16-bit mono loop, as decoded by snd-ali5451.
 * A failed write may have reached the device. Never free the sample based
 * on a return code, retry a launch, or write into an unknown voice bank. */
static int ali_synth_start(struct ali_synth_probe *p,
                           const struct ali_synth_ops *io, void *ctx,
                           const struct ali_synth_sample *s)
{
    uint32_t cir;
    int ok;
    if (!p || p->state != ALI_SYNTH_FRESH ||
        !ali_synth_check(io, ctx, s) || !ali_synth_running(io, ctx, 1) ||
        !ali_synth_eq(io, ctx, 0x98, 2, 0) ||
        io->read32(ctx, 0xa0, &cir) != 1 || cir == UINT32_MAX ||
        (cir & 31) != 0)
        return 0;
    p->sample = *s;
    p->state = ALI_SYNTH_HELD;
    ok = io->select(ctx, (uint8_t)(cir | 1)) == 1 &&
        ali_synth_eq(io, ctx, 0xa0, 31, 1) &&
        io->write32(ctx, 0xe0, 0) == 1 &&
        io->write32(ctx, 0xe4, s->start) == 1 &&
        io->write32(ctx, 0xe8, 0x00ff1000UL) == 1 &&
        io->write32(ctx, 0xf0, 0x8000b000UL) == 1 &&
        io->write32(ctx, 0xf4, 0x30000000UL) == 1 &&
        io->write32(ctx, 0xf8, 0x30000000UL) == 1 &&
        ali_synth_eq(io, ctx, 0xe4, UINT32_MAX, s->start) &&
        ali_synth_eq(io, ctx, 0xe8, UINT32_MAX, 0x00ff1000UL);
    /* Only restore if we can still identify this transaction's bank. */
    if (ali_synth_eq(io, ctx, 0xa0, 31, 1)) {
        if (io->select(ctx, (uint8_t)cir) != 1)
            ok = 0;
    } else {
        ok = 0;
    }
    if (!ok || !ali_synth_eq(io, ctx, 0xa0, 31, 0) ||
        !ali_synth_running(io, ctx, 1) ||
        io->write32(ctx, 0x80, 2) != 1 || !ali_synth_running(io, ctx, 3))
        return 0;
    p->state = ALI_SYNTH_PLAYING;
    return 1;
}
/* Does not authorize releasing pinned memory, even on a clean stop.
 * Write STOP bit 1 only. Never acknowledge voice 0 or global status. */
static int ali_synth_stop(struct ali_synth_probe *p,
                          const struct ali_synth_ops *io, void *ctx)
{
    uint32_t t, n, elapsed;
    unsigned i;
    if (!p || (p->state != ALI_SYNTH_PLAYING && p->state != ALI_SYNTH_HELD) ||
        p->stop_attempted || !ali_synth_check(io, ctx, &p->sample) ||
        !ali_synth_eq(io, ctx, 0xa0, 31, 0) ||
        !ali_synth_eq(io, ctx, 0xa4, UINT32_MAX, 1))
        return 0;
    p->stop_attempted = 1;
    p->state = ALI_SYNTH_HELD;
    if (io->write32(ctx, 0x84, 2) != 1 || !ali_synth_running(io, ctx, 1) ||
        io->read32(ctx, 0xc8, &t) != 1 || t == UINT32_MAX)
        return 0;
    for (i = 0; i < 4096; i++) {
        if (io->read32(ctx, 0xc8, &n) != 1 || n == UINT32_MAX)
            return 0;
        elapsed = n - t;
        if (elapsed >= 0x80000000UL)
            return 0;
        if (elapsed >= 2) {
            if (!ali_synth_running(io, ctx, 1))
                return 0;
            p->state = ALI_SYNTH_STOPPED;
            return 1;
        }
    }
    return 0;
}
#endif
