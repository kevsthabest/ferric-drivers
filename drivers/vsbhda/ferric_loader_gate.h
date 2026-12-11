/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_LOADER_GATE_H
#define FERRIC_LOADER_GATE_H

enum ferric_phase { FERRIC_IDLE, FERRIC_ARMED, FERRIC_HELD, FERRIC_CLOSED };
enum ferric_arm_result { FERRIC_CLEAN_REFUSAL, FERRIC_STARTED, FERRIC_RETAIN };
enum ferric_ready_bits {
    FERRIC_ISR_READY = 1, FERRIC_IRQ_MASKED = 2, FERRIC_PINNED_ROUTE = 4,
    FERRIC_ALL_READY = 7
};
struct ferric_loader_gate { enum ferric_phase phase; };
typedef int (*ferric_action)(void *);
typedef int (*ferric_rate_action)(void *, int, int, int);

/* While the guarded backend has no admitted IRQ or ring, it must never fall
 * through to the normal card's setrate callback. Its explicit preparation
 * hook must touch software state only: no device I/O or DMA arming. */
static int ferric_prepare_rate(int guarded, ferric_rate_action legacy,
                               ferric_rate_action prepare, void *context,
                               int requested, int channels, int bits)
{
    if (!guarded)
        return legacy ? legacy(context, requested, channels, bits) : 0;
    if (requested < 4000 || requested > 48000 || channels != 2 || bits != 16 ||
        !prepare)
        return 0;
    {
        int prepared = prepare(context, requested, channels, bits);
        return prepared >= 4000 && prepared <= 48000 ? prepared : 0;
    }
}

/* Only a positive driver acknowledgement can reach STARTED. Unknown or
 * possibly mutating failures retain, including any attempted re-entry. */
static int ferric_start_checked(struct ferric_loader_gate *g, unsigned ready,
                                ferric_action arm, void *context)
{
    int result;
    if (g->phase != FERRIC_IDLE)
        return FERRIC_RETAIN;
    if (ready != FERRIC_ALL_READY || !arm)
        return FERRIC_CLEAN_REFUSAL;
    g->phase = FERRIC_HELD;
    result = arm(context);
    if (result == FERRIC_CLEAN_REFUSAL)
        g->phase = FERRIC_IDLE;
    else if (result == FERRIC_STARTED)
        g->phase = FERRIC_ARMED;
    else
        return FERRIC_RETAIN;
    return result;
}

/* Called before releasing either the resident process, its interrupt
 * handler, or the pinned buffers. A failed stop cannot be retried. */
static int ferric_close_checked(struct ferric_loader_gate *g,
                                ferric_action stop, void *context)
{
    if (g->phase == FERRIC_HELD)
        return 0;
    if (g->phase == FERRIC_ARMED) {
        g->phase = FERRIC_HELD;
        if (!stop || stop(context) != 1)
            return 0;
    }
    g->phase = FERRIC_CLOSED;
    return 1;
}
#endif
