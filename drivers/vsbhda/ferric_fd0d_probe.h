/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_FD0D_PROBE_H
#define FERRIC_FD0D_PROBE_H

#include <stdint.h>
#include "DPMI.H"
#include "LINEAR.H"

static int ferric_fd0d_request(uint16_t segment, uint16_t entry, uint16_t op, uint16_t token,
                          uint16_t *reply)
{
    __dpmi_regs r = {0};
    r.x.cs = segment;
    r.x.ip = entry;
    r.x.ax = 8;
    r.x.cx = 0x5052;
    r.x.si = op;
    r.x.di = token;
    if (__dpmi_simulate_real_mode_procedure_retf(&r) ||
        (r.x.flags & 1) || r.x.cx != 0x5052 || r.x.dx != 0x414c)
        return -1;
    if (r.x.ax)
        return r.x.bx == 0 ? r.x.ax : -1;
    *reply = r.x.bx;
    return 0;
}

/* HDPMI 3.24 may invoke the saved real-mode handler directly for 0300h.
 * Use an actual V86 INT 2Fh so Jemm's multiplex hook sees the request.
 * Restore the scratch bytes immediately; no resident transfer buffer use. */
static const char *ferric_fd0d_probe(unsigned long linear, uint16_t *segment,
                                     uint16_t *entry, int *status)
{
    __dpmi_regs r = {0}, v = {0};
    uint16_t reply = 0;
    volatile unsigned char *scratch;
    unsigned char saved[3];
    int error;
    *status = 0;
    if (linear < 0x500UL || linear > 0x9fffdUL)
        return "FD0D V86 lookup unavailable; no SB probe or trap changes";
    scratch = NearPtr(linear);
    saved[0] = scratch[0]; saved[1] = scratch[1]; saved[2] = scratch[2];
    scratch[0] = 0xcd; scratch[1] = 0x2f; scratch[2] = 0xcb;
    r.x.cs = linear >> 4;
    r.x.ip = linear & 15;
    r.x.ax = 0x1684;
    r.x.bx = 0xfd0d;
    error = __dpmi_simulate_real_mode_procedure_retf(&r);
    scratch[0] = saved[0]; scratch[1] = saved[1]; scratch[2] = saved[2];
    if (error)
        return "FD0D V86 lookup failed; no SB probe or trap changes";
    if (!(r.x.es | r.x.di))
        return "FD0D provider absent; no SB probe or trap changes";
    *segment = v.x.cs = r.x.es;
    *entry = v.x.ip = r.x.di;
    if (__dpmi_simulate_real_mode_procedure_retf(&v) || (v.x.flags & 1) ||
        v.x.ax != 0x0101 || v.x.bx != 0xfd0d || v.x.cx != 0x484c || v.x.dx != 0x414c)
        return "FD0D identity refused before trap checks";
    if (ferric_fd0d_request(*segment, *entry, 0, 0, &reply) || reply != 4)
        return "FD0D preflight ABI refused before trap checks";
    *status = ferric_fd0d_request(*segment, *entry, 5, 0, &reply);
    if (*status || reply != 1) {
        if (!*status)
            *status = -1;
        return "FD0D readiness refused before trap checks";
    }
    return 0;
}

#endif
