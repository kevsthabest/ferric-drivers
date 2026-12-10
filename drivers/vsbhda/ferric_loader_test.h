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

static int ferric_loader_test(void)
{
    struct ferric_loader_gate g;
    struct ferric_fixture t = {0, 0, FERRIC_STARTED, 1};
    unsigned i;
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
