/* SPDX-License-Identifier: GPL-2.0-only
 * VSBHDA loader diagnostic. Never exposes playback callbacks.
 * Do not issue the reserved command to older providers that could arm DMA.
 */
#include <conio.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include "AUISTRUC.H"
#include "LINEAR.H"
#include "DPMIDRV.H"
#include "ali_route_status.h"
#include "ali_voice0.h"

#define STAND_DDB      0xfd0dU
#define STAND_MARKER   0x414cU
#define STAND_VERSION  0x0000U
#define STAND_PLAYBACK 0x0004U
#define STAND_MAGIC    0x504cU
#define STAND_HELD     0x484cU

extern unsigned int _linear_rmstack;
extern unsigned char bOMode;

/* No use of the DOS transfer buffer after the JLOAD lookup. Only
 * callers that have confirmed the provider ABI may use this handle. */
static int query_route(uint16_t segment, uint16_t entry, struct ali_route_result *route)
{
    __dpmi_regs regs = {0};
    regs.x.cs = segment;
    regs.x.ip = entry;
    regs.x.ax = 5;
    regs.x.cx = ALI_ROUTE_REQ;
    if (__dpmi_simulate_real_mode_procedure_retf(&regs))
        return ALI_ROUTE_INVALID;
    return ali_decode_route(route, regs.x.flags, regs.x.ax, regs.x.bx, regs.x.cx, regs.x.dx);
}

/* Private ALIASET review verb. An older provider can only refuse AX=8.
 * Transport failures and malformed success replies never become grants. */
static int preflight_call(uint16_t segment, uint16_t entry,
                          uint16_t op, uint16_t token, uint16_t *result)
{
    __dpmi_regs r = {0};
    r.x.cs = segment;
    r.x.ip = entry;
    r.x.ax = 8;
    r.x.cx = 0x5052;
    r.x.si = op;
    r.x.di = token;
    if (__dpmi_simulate_real_mode_procedure_retf(&r) ||
        (r.x.flags & 1) || r.x.cx != 0x5052 || r.x.dx != STAND_MARKER)
        return -1;
    if (r.x.ax) return r.x.bx == 0 ? r.x.ax : -1;
    *result = r.x.bx;
    return 0;
}

static int preflight_read(void *unused, uint16_t port, uint32_t *value)
{
    (void)unused;
    switch (port) {
    case 0xed80: case 0xed84: case 0xed98: case 0xeda4: case 0xedb0: case 0xedc8:
        *value = inpd(port);
        return 1;
    }
    return 0;
}

static void probe_owned_idle(uint16_t segment, uint16_t entry)
{
    uint16_t token = 0, reply = 0;
    int status, idle, current, released;
    if (preflight_call(segment, entry, 0, 0, &reply) || (reply != 1 && reply != 2 && reply != 3 && reply != 4)) {
        printf("ALIPREF: provider preflight unavailable\n");
        return;
    }
    status = preflight_call(segment, entry, 1, 0, &token);
    if (status != 0 || !token) {
        if (status < 0 || (status == 0 && !token))
            printf("ALIPREF: reservation response uncertain; playback held\n");
        else
            printf("ALIPREF: reservation refused status=%d\n", status);
        return;
    }
    /* No card/ring/ISR exists yet. STATUS only: always release the
     * read-only reservation, even if the route drifts or the chip is busy. */
    current = preflight_call(segment, entry, 2, token, &reply) == 0 && reply == token;
    idle = current && ali_voice0_preroute_idle(preflight_read, NULL);
    if (idle)
        current = preflight_call(segment, entry, 2, token, &reply) == 0 && reply == token;
    released = preflight_call(segment, entry, 3, token, &reply) == 0 && reply == token;
    if (!released)
        printf("ALIPREF: reservation retained; playback held\n");
    else if (idle && current)
        printf("ALIPREF: address engines idle; reservation released\n");
    else
        printf("ALIPREF: idle not established; reservation released\n");
}

static int diagnose(struct audioout_info_s *aui)
{
    __dpmi_regs lookup = {0}, version = {0}, grant = {0};
    volatile unsigned char *scratch;
    unsigned char saved[3];
    int error, status;
    struct ali_route_result route;
    (void)aui;
    bOMode = 1;
    if (_linear_rmstack < 0x500UL || _linear_rmstack > 0x9fffdUL) {
        printf("ALISTAND: no conventional DOS transfer buffer\n");
        return 0;
    }
    scratch = NearPtr(_linear_rmstack);
    saved[0] = scratch[0]; saved[1] = scratch[1]; saved[2] = scratch[2];
    scratch[0] = 0xcd; scratch[1] = 0x2f; scratch[2] = 0xcb;
    lookup.x.cs = _linear_rmstack >> 4;
    lookup.x.ip = _linear_rmstack & 15;
    lookup.x.ax = 0x1684;
    lookup.x.bx = STAND_DDB;
    error = __dpmi_simulate_real_mode_procedure_retf(&lookup);
    scratch[0] = saved[0]; scratch[1] = saved[1]; scratch[2] = saved[2];
    if (error || !(lookup.x.es | lookup.x.di)) {
        printf("ALISTAND: ALIASET.JLM (FD0D) not loaded\n");
        return 0;
    }
    version.x.cs = lookup.x.es;
    version.x.ip = lookup.x.di;
    version.x.ax = STAND_VERSION;
    if (__dpmi_simulate_real_mode_procedure_retf(&version) ||
        (version.x.flags & 1) || version.x.ax != ALI_ROUTE_ABI ||
        version.x.bx != STAND_DDB || version.x.dx != STAND_MARKER ||
        version.x.cx != STAND_HELD) {
        printf("ALISTAND: provider ABI mismatch\n");
        return 0;
    }
    status = query_route(lookup.x.es, lookup.x.di, &route);
    if (status == ALI_ROUTE_INVALID) {
        printf("ALIROUTE: invalid response\n");
        return 0;
    }
    if (status == ALI_ROUTE_UNAVAILABLE)
        printf("ALIROUTE: no prepared codec route\n");
    else
        printf("ALIROUTE: prepared port=%X IRQ=%u rev=%u; playback held\n",
               (unsigned)route.port, (unsigned)route.irq, (unsigned)route.revision);

    probe_owned_idle(lookup.x.es, lookup.x.di);

    grant.x.cs = lookup.x.es;
    grant.x.ip = lookup.x.di;
    grant.x.ax = STAND_PLAYBACK;
    grant.x.cx = STAND_MAGIC;
    if (__dpmi_simulate_real_mode_procedure_retf(&grant) ||
        !(grant.x.flags & 1) || grant.x.ax != 4 || grant.x.bx != 0 ||
        grant.x.cx != 0 || grant.x.dx != STAND_MARKER) {
        printf("ALISTAND: unexpected playback response\n");
        return 0;
    }
    printf("ALISTAND: playback held; no card installed\n");
    return 0;
}

const struct sndcard_info_s ALISTAND_sndcard_info = {
    "ALISTAND", 0, diagnose, NULL, NULL, NULL, NULL,
    NULL, NULL, NULL, NULL, NULL, NULL, 0
};
