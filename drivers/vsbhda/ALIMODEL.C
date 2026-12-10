/* SPDX-License-Identifier: GPL-2.0-only
 * Opt-in VSBHDA/Jemm transport rehearsal. Always refuses real playback.
 */
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include "AUISTRUC.H"
#include "LINEAR.H"
#include "DPMIDRV.H"
#include "alilease.h"
extern unsigned int _linear_rmstack;
extern unsigned char bOMode;
#define MODEL_DDB     0xfd0dU
#define MODEL_VERSION 0x4d00U
#define MODEL_CHECK   0x4d01U
#define MODEL_ABI     0x0100U
#define MODEL_MARKER  0x4d54U

static int check_local_policy(void)
{
    /* Synthetic literals only. No values come from PCI, DMA, or provider. */
    struct ali_lease lease = {0};
    struct ali_grant grant = {1, 0x545110b9UL, 0xc000, 48, 1, 11, 0, ALI_CODEC_ONLY};
    const struct ali_ring ring = {0x1000, 4096, 2048, 0x1fff, 1, 1};
    struct ali_stop stop = {1, 0x1000, 4096, ALI_STOP_ALL ^ ALI_STOP_DMA_DRAINED};
    if (ali_bind(&lease, &grant, &ring))
        return 0;
    grant.kind = ALI_PLAYBACK;
    if (!ali_bind(&lease, &grant, &ring) || !ali_begin_arm(&lease, &grant) ||
        ali_begin_arm(&lease, &grant) || ali_accept_stop(&lease, &stop))
        return 0;
    stop.evidence = ALI_STOP_ALL;
    return ali_accept_stop(&lease, &stop) && lease.phase == ALI_RELEASED;
}

static int diagnose(struct audioout_info_s *aui)
{
    __dpmi_regs lookup = {0}, version = {0}, result = {0};
    volatile unsigned char *scratch;
    unsigned char saved[3];
    int error;
    (void)aui;
    bOMode = 1;
    if (_linear_rmstack < 0x500UL || _linear_rmstack > 0x9fffdUL) {
        printf("ALIMODEL: no conventional DOS transfer buffer\n");
        return 0;
    }
    /* JLOAD lookup intercepts the V86 INT instruction, not DPMI 0300h.
       Borrow and restore the three DOS bytes even when DPMI fails. */
    scratch = NearPtr(_linear_rmstack);
    saved[0] = scratch[0]; saved[1] = scratch[1]; saved[2] = scratch[2];
    scratch[0] = 0xcd; scratch[1] = 0x2f; scratch[2] = 0xcb;
    lookup.x.cs = _linear_rmstack >> 4;
    lookup.x.ip = _linear_rmstack & 15;
    lookup.x.ax = 0x1684;
    lookup.x.bx = MODEL_DDB;
    error = __dpmi_simulate_real_mode_procedure_retf(&lookup);
    scratch[0] = saved[0]; scratch[1] = saved[1]; scratch[2] = saved[2];
    if (error || !(lookup.x.es | lookup.x.di)) {
        printf("ALIMODEL: standalone provider not found\n");
        return 0;
    }
    version.x.cs = lookup.x.es;
    version.x.ip = lookup.x.di;
    version.x.ax = MODEL_VERSION;
    if (__dpmi_simulate_real_mode_procedure_retf(&version) ||
        (version.x.flags & 1) || version.x.ax != MODEL_ABI ||
        version.x.bx != MODEL_DDB || version.x.dx != MODEL_MARKER ||
        version.x.cx != 1) {
        printf("ALIMODEL: model ABI not accepted\n");
        return 0;
    }
    result.x.cs = lookup.x.es;
    result.x.ip = lookup.x.di;
    result.x.ax = MODEL_CHECK;
    result.x.cx = 0xffff; /* Detect an ABI which leaves the capability unchanged. */
    if (__dpmi_simulate_real_mode_procedure_retf(&result) ||
        (result.x.flags & 1) || result.x.ax ||
        result.x.bx != MODEL_DDB || result.x.dx != MODEL_MARKER || result.x.cx) {
        printf("ALIMODEL: model result not accepted\n");
        return 0;
    }
    if (!check_local_policy()) {
        printf("ALIMODEL: synthetic lease policy failed\n");
        return 0;
    }
    printf("ALIMODEL: cold model checked; no playback lease\n");
    return 0; /* Never bind a card or expose playback callbacks. */
}

const struct sndcard_info_s ALIMODEL_sndcard_info = {
    "ALIMODEL", 0, diagnose, NULL, NULL, NULL, NULL,
    NULL, NULL, NULL, NULL, NULL, NULL, 0
};
