/* Opt-in VSBHDA detection compatibility probe. Never advertises a card,
 * installs a callback, allocates DMA, prepares hardware or falls back to FD01. */
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include "AUISTRUC.H"
#include "LINEAR.H"
#include "DPMIDRV.H"

extern unsigned int _linear_rmstack;
extern unsigned char bOMode;

#define ALIAUD_DDB       0xfd0d
#define ALIAUD_ABI       0x0100
#define ALIAUD_MARKER    0x414c
#define ALIAUD_GRADE     0x0002
#define INVENTORY_ONLY   1

static int diagnose(struct audioout_info_s *aui)
{
    __dpmi_regs lookup = {0}, version = {0}, grade = {0};
    volatile unsigned char *scratch;
    unsigned char old[3];
    int result;

    (void)aui;
    bOMode = 1;
    if (_linear_rmstack < 0x500UL || _linear_rmstack > 0x9fffdUL) {
        printf("ALIPREV: no conventional DOS transfer buffer\n");
        return 0;
    }
    /* V86 INT 2Fh must execute in a tiny thunk; DPMI's real-mode interrupt
       simulation would skip the JLOAD interception. Restore borrowed bytes
       on both success and failure, before giving the DOS buffer back. */
    scratch = NearPtr(_linear_rmstack);
    old[0] = scratch[0];
    old[1] = scratch[1];
    old[2] = scratch[2];
    scratch[0] = 0xcd;
    scratch[1] = 0x2f;
    scratch[2] = 0xcb;
    lookup.x.cs = _linear_rmstack >> 4;
    lookup.x.ip = _linear_rmstack & 15;
    lookup.x.ax = 0x1684;
    lookup.x.bx = ALIAUD_DDB;
    result = __dpmi_simulate_real_mode_procedure_retf(&lookup);
    scratch[0] = old[0];
    scratch[1] = old[1];
    scratch[2] = old[2];
    if (result || !(lookup.x.es | lookup.x.di)) {
        printf("ALIPREV: standalone provider not found\n");
        return 0;
    }
    version.x.cs = lookup.x.es;
    version.x.ip = lookup.x.di;
    if (__dpmi_simulate_real_mode_procedure_retf(&version) ||
        (version.x.flags & 1) || version.x.ax != ALIAUD_ABI ||
        version.x.bx != ALIAUD_DDB || version.x.dx != ALIAUD_MARKER) {
        printf("ALIPREV: standalone ABI not accepted\n");
        return 0;
    }
    grade.x.cs = lookup.x.es;
    grade.x.ip = lookup.x.di;
    grade.x.ax = ALIAUD_GRADE;
    if (__dpmi_simulate_real_mode_procedure_retf(&grade) ||
        (grade.x.flags & 1) || grade.x.dx != ALIAUD_MARKER ||
        grade.x.ax != INVENTORY_ONLY || grade.x.bx || grade.x.cx) {
        printf("ALIPREV: standalone grade not accepted\n");
        return 0;
    }
    printf("ALIPREV: ABI 1.0 inventory only; no playback lease\n");
    /* No hardware ownership is handed to VSBHDA. Returning zero tells
       its loader to discard us, even after a successful ABI diagnostic. */
    return 0;
}

const struct sndcard_info_s ALIPREV_sndcard_info = {
    "ALIPREV", 0, diagnose, NULL, NULL, NULL, NULL,
    NULL, NULL, NULL, NULL, NULL, NULL, 0
};
