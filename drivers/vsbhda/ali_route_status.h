/* SPDX-License-Identifier: GPL-2.0-only
 * Scalar route status exchanged with the ALIASET review provider.
 * A prepared route is not authority to arm DMA or unmask any IRQ. */
#ifndef FERRIC_ALI_ROUTE_STATUS_H
#define FERRIC_ALI_ROUTE_STATUS_H
#include <stdint.h>

enum ali_route_status { ALI_ROUTE_INVALID, ALI_ROUTE_UNAVAILABLE, ALI_ROUTE_PREPARED };
enum { ALI_ROUTE_REQ = 0x524f, ALI_ROUTE_ABI = 0x0101, ALI_ROUTE_MARKER = 0x414c };
struct ali_route_result { uint16_t port; uint8_t irq, revision; };

static int ali_decode_route(struct ali_route_result *route, uint16_t flags,
                            uint16_t ax, uint16_t bx, uint16_t cx, uint16_t dx)
{
    route->port = 0;
    route->irq = 0;
    route->revision = 0;
    if ((flags & 1) || dx != ALI_ROUTE_MARKER)
        return ALI_ROUTE_INVALID;
    if ((ax == 2 || ax == 3) && !bx && !cx)
        return ALI_ROUTE_UNAVAILABLE;
    if (ax || cx != 0x0b01 || bx < 0x1000 || bx > 0xfe00 || (bx & 255))
        return ALI_ROUTE_INVALID;
    route->port = bx;
    route->irq = 11;
    route->revision = 1;
    return ALI_ROUTE_PREPARED;
}
#endif
