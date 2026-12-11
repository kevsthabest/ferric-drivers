/* SPDX-License-Identifier: GPL-2.0-only
 * Synthetic callbacks only. Used by both the host and the review DOS EXE. */
#ifndef FERRIC_LOADER_TEST_H
#define FERRIC_LOADER_TEST_H
#include "ferric_loader_gate.h"

struct ferric_fixture { int arms, stops, arm_result, stop_result; };
static int ferric_fixture_arm(void *p)
{
    struct ferric_fixture *t = p;
    ++t->arms;
    return t->arm_result;
}
static int ferric_fixture_stop(void *p)
{
    struct ferric_fixture *t = p;
    ++t->stops;
    return t->stop_result;
}

struct ferric_rate_fixture { int legacy_calls, prepare_calls, prepared_rate; };
static int ferric_fixture_legacy_rate(void *p, int rate, int channels, int bits)
{
    struct ferric_rate_fixture *t = p;
    ++t->legacy_calls;
    return rate + channels + bits;
}
static int ferric_fixture_prepare_rate(void *p, int rate, int channels, int bits)
{
    struct ferric_rate_fixture *t = p;
    ++t->prepare_calls;
    if (rate != 44100 || channels != 2 || bits != 16)
        return -1;
    return t->prepared_rate;
}
static int ferric_rate_test(void)
{
    struct ferric_rate_fixture t = {0, 0, 0};
    if (ferric_prepare_rate(1, ferric_fixture_legacy_rate, 0, &t, 44100, 2, 16) ||
        ferric_prepare_rate(1, ferric_fixture_legacy_rate, ferric_fixture_prepare_rate,
                            &t, 44100, 1, 16) ||
        ferric_prepare_rate(1, ferric_fixture_legacy_rate, ferric_fixture_prepare_rate,
                            &t, 44100, 2, 8) || t.legacy_calls || t.prepare_calls)
        return 1;
    if (ferric_prepare_rate(1, ferric_fixture_legacy_rate, ferric_fixture_prepare_rate,
                            &t, 44100, 2, 16) || t.legacy_calls || t.prepare_calls != 1)
        return 2;
    t.prepared_rate = 48001;
    if (ferric_prepare_rate(1, ferric_fixture_legacy_rate, ferric_fixture_prepare_rate,
                            &t, 44100, 2, 16) || t.legacy_calls || t.prepare_calls != 2)
        return 3;
    t.prepared_rate = 44100;
    if (ferric_prepare_rate(1, ferric_fixture_legacy_rate, ferric_fixture_prepare_rate,
                            &t, 44100, 2, 16) != 44100 ||
        t.legacy_calls || t.prepare_calls != 3)
        return 4;
    if (ferric_prepare_rate(0, ferric_fixture_legacy_rate, ferric_fixture_prepare_rate,
                            &t, 22050, 1, 8) != 22059 ||
        t.legacy_calls != 1 || t.prepare_calls != 3)
        return 5;
    return 0;
}

struct ferric_irq_fixture {
    unsigned mask, unmask_residual, trace;
    int publish_success;
};
static unsigned ferric_fixture_irq_mask(void *p)
{
    return ((struct ferric_irq_fixture *)p)->mask;
}
static void ferric_fixture_unmask(void *p, unsigned irq)
{
    struct ferric_irq_fixture *t = p;
    t->trace = t->trace * 10 + 2;
    t->mask &= ~((1U << irq) | (1U << 2));
    t->mask |= t->unmask_residual;
}
static void ferric_fixture_remask(void *p, unsigned irq)
{
    struct ferric_irq_fixture *t = p;
    t->trace = t->trace * 10 + 3;
    t->mask |= 1U << irq;
}
static int ferric_fixture_publish(void *p)
{
    struct ferric_irq_fixture *t = p;
    t->trace = t->trace * 10 + 1;
    return t->publish_success;
}
static int ferric_boot_test(void)
{
    struct ferric_loader_gate g = {FERRIC_IDLE};
    struct ferric_irq_fixture f = {0, 0, 0, 1};
    struct ferric_fixture q = {0, 0, FERRIC_STARTED, 1};
    unsigned i, const_mask = (1U << 11) | (1U << 2) | (1U << 9);
    if (ferric_irq_masked(5, const_mask) || ferric_irq_masked(11, 1U << 2) ||
        !ferric_irq_masked(11, 1U << 11))
        return 1;
    if (ferric_finish_irq(&g, 11, ferric_fixture_irq_mask, ferric_fixture_unmask,
                          ferric_fixture_remask, ferric_fixture_publish, &f) ||
        f.trace || !ferric_close_boot(&g, ferric_fixture_stop, &q) || q.stops)
        return 2;
    /* Test successful activation, IRQ readback failure, cascade readback
     * failure, and software publish refusal. Other PIC lines survive. */
    for (i = 0; i < 4; ++i) {
        int ok;
        g.phase = FERRIC_ARMED;
        f.mask = const_mask;
        f.trace = 0;
        f.unmask_residual = i == 1 ? 1U << 11 : (i == 2 ? 1U << 2 : 0);
        f.publish_success = i != 3;
        ok = ferric_finish_irq(&g, 11, ferric_fixture_irq_mask, ferric_fixture_unmask,
                               ferric_fixture_remask, ferric_fixture_publish, &f);
        if (ok != (i == 0) || f.trace != (i == 0 ? 12U : (i == 3 ? 13U : 123U)) ||
            !(f.mask & (1U << 9)) || ferric_irq_masked(11, f.mask) == ok ||
            (!ok && g.phase != FERRIC_HELD))
            return 3;
        if (ferric_close_boot(&g, ferric_fixture_stop, &q) ||
            q.stops != 1 || g.phase != FERRIC_HELD ||
            ferric_close_boot(&g, ferric_fixture_stop, &q) || q.stops != 1)
            return 4;
    }
    return 0;
}

static int ferric_loader_test(void)
{
    struct ferric_loader_gate g;
    struct ferric_fixture t = {0, 0, FERRIC_STARTED, 1};
    unsigned i;
    int rate_result = ferric_rate_test();
    int boot_result = ferric_boot_test();
    if (rate_result)
        return 10 + rate_result;
    if (boot_result)
        return 20 + boot_result;
    g.phase = FERRIC_IDLE;
    for (i = 0; i < FERRIC_ALL_READY; ++i)
        if (ferric_start_checked(&g, i, ferric_fixture_arm, &t) != FERRIC_CLEAN_REFUSAL ||
            t.arms || g.phase != FERRIC_IDLE)
            return 1;
    t.arm_result = FERRIC_CLEAN_REFUSAL;
    if (ferric_start_checked(&g, 7, ferric_fixture_arm, &t) != FERRIC_CLEAN_REFUSAL ||
        g.phase != FERRIC_IDLE || !ferric_close_checked(&g, ferric_fixture_stop, &t) || t.stops)
        return 2;
    g.phase = FERRIC_IDLE;
    t.arm_result = -9;
    if (ferric_start_checked(&g, 7, ferric_fixture_arm, &t) != FERRIC_RETAIN ||
        ferric_close_checked(&g, ferric_fixture_stop, &t) || t.stops)
        return 3;
    g.phase = FERRIC_IDLE;
    t.arm_result = FERRIC_STARTED;
    t.stop_result = 0;
    if (ferric_start_checked(&g, 7, ferric_fixture_arm, &t) != FERRIC_STARTED ||
        ferric_close_checked(&g, ferric_fixture_stop, &t) ||
        ferric_close_checked(&g, ferric_fixture_stop, &t) || t.stops != 1 ||
        ferric_start_checked(&g, 7, ferric_fixture_arm, &t) != FERRIC_RETAIN)
        return 4;
    g.phase = FERRIC_IDLE;
    t.stop_result = 1;
    if (ferric_start_checked(&g, 7, ferric_fixture_arm, &t) != FERRIC_STARTED ||
        !ferric_close_checked(&g, ferric_fixture_stop, &t) ||
        !ferric_close_checked(&g, ferric_fixture_stop, &t) ||
        t.arms != 4 || t.stops != 2 || g.phase != FERRIC_CLOSED)
        return 5;
    return 0;
}
#endif
