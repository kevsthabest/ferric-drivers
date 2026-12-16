#ifndef FERRIC_GF1_TRAP_BRIDGE_H
#define FERRIC_GF1_TRAP_BRIDGE_H
#include "guest.h"

/* Common entry after the specific monitor has decoded the I/O instruction.
 * Width is bytes (not raw monitor flags). On owned ports an unsupported
 * width is swallowed rather than leaked to real hardware. */
static inline int gf1_trap_bridge(struct gf1_guest *g, unsigned port,
    unsigned width, int write, uint32_t *eax)
{
    uint16_t value;
    uint32_t mask;
    if (!g || !g->enabled || !eax || port < 0x342 || port > 0x347 ||
        port == 0x346)
        return 0;
    if (width != 1 && width != 2 && width != 4) return 0;
    mask = width == 1 ? UINT32_C(0xff) :
           width == 2 ? UINT32_C(0xffff) : UINT32_C(0xffffffff);
    value = (uint16_t)*eax;
    if (!gf1_guest_access(g,port,width,write,&value)) {
        if (!write) *eax |= mask;
    } else if (!write) {
        *eax = (*eax & ~mask) | (value & mask);
    }
    return 1;
}
#endif
