#ifndef FERRIC_GF1_GUEST_H
#define FERRIC_GF1_GUEST_H
#include "gf1.h"

/* No host I/O: owns only the five modeled DOS ports, and only after admission. */
struct gf1_guest { struct gf1 core; unsigned enabled; };
typedef int (*gf1_port_claimed)(void *, unsigned);

static inline int gf1_guest_init(struct gf1_guest *g, int opt_in,
    gf1_port_claimed claimed, void *ctx, uint8_t *ram, size_t bytes)
{
    static const unsigned ports[] = {0x342,0x343,0x344,0x345,0x347};
    unsigned i;
    if (!g) return 0;
    g->enabled = 0;
    if (!opt_in || !claimed) return 0;
    for (i=0; i<sizeof(ports)/sizeof(ports[0]); ++i)
        if (claimed(ctx, ports[i])) return 0;
    g->enabled = (unsigned)gf1_init(&g->core, ram, bytes);
    return (int)g->enabled;
}

static inline int gf1_guest_access(struct gf1_guest *g, unsigned port,
    unsigned width, int write, uint16_t *value)
{
    if (!g || !g->enabled || port < 0x342 || port > 0x347 || !value)
        return 0;
    return write ? gf1_write(&g->core,port-0x240,width,*value)
                 : gf1_read(&g->core,port-0x240,width,value);
}
#endif
