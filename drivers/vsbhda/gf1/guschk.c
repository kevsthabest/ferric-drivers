/* SPDX-License-Identifier: GPL-2.0-only */
/* Nonresident protected-mode diagnostic. Unconditionally rejects arguments.
 * Link only HX/Watcom startup and the pinned DPMI/linear helpers. */
#include <stdint.h>
#include "ferric_fd0d_probe.h"

static unsigned long alloc_probe(int *);
#pragma aux alloc_probe = \
    "mov bx, 40h" \
    "mov ax, 100h" \
    "int 31h" \
    "sbb bx, bx" \
    "not bx" \
    "and ax, bx" \
    "and dx, bx" \
    "mov [ecx], dx" \
    "movzx eax, ax" \
    "shl eax, 4" \
    parm [ecx] \
    modify exact [bx dx eax]

/* Match pinned VSBHDA DPRINTF's OM_DOS route. No protected-mode far
 * buffer pointer crosses into the DOS translation layer: each byte is DL. */
static void dos_stdout_char(unsigned char);
#pragma aux dos_stdout_char = \
    "mov ah, 2" \
    "int 21h" \
    parm [dl] \
    modify exact [eax edx]

static void say(const char *s)
{
    while (*s)
        dos_stdout_char((unsigned char)*s++);
}

static void status_line(int status)
{
    char digits[6];
    unsigned n = status < 0 ? (unsigned)-status : (unsigned)status;
    unsigned i = sizeof(digits)-1;
    digits[i] = 0;
    do {
        digits[--i] = '0' + n%10;
        n /= 10;
    } while (n && i);
    say(" (status=");
    if (status < 0)
        say("-");
    say(digits+i);
    say(")");
}

int main(int argc, char **argv)
{
    int selector = 0, status = 0;
    unsigned long linear;
    uint16_t segment, entry;
    const char *reason;
    (void)argv;
    if (argc != 1) {
        say("GUSCHK: check-only; arguments refused before FD0D lookup\r\n");
        return 2;
    }
    linear=alloc_probe(&selector);
    reason=ferric_fd0d_probe(selector ? linear : 0, &segment, &entry, &status);
    if (selector && __dpmi_free_dos_memory(selector)) {
        say("GUSCHK: temporary DOS buffer cleanup failed; stop\r\n");
        return 1;
    }
    if (reason) {
        say("GUSCHK: ");
        say(reason);
        if (status)
            status_line(status);
        say("\r\n");
        return 1;
    }
    say("GUSCHK: FD0D passive readiness confirmed; no SB probe or trap changes\r\n");
    return 0;
}
