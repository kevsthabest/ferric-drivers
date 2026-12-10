/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include "ali_route_status.h"
int main(void)
{
    struct ali_route_result r;
    assert(ali_decode_route(&r, 0, 0, 0xed00, 0x0b01, 0x414c) == ALI_ROUTE_PREPARED);
    assert(r.port == 0xed00 && r.irq == 11 && r.revision == 1);
    assert(ali_decode_route(&r, 0, 2, 0, 0, 0x414c) == ALI_ROUTE_UNAVAILABLE);
    assert(!r.port && !r.irq && !r.revision);
    assert(ali_decode_route(&r, 0, 3, 0, 0, 0x414c) == ALI_ROUTE_UNAVAILABLE);
    assert(ali_decode_route(&r, 0, 3, 0xed00, 0, 0x414c) == ALI_ROUTE_INVALID);
    assert(ali_decode_route(&r, 1, 0, 0xed00, 0x0b01, 0x414c) == ALI_ROUTE_INVALID);
    assert(ali_decode_route(&r, 0, 0, 0xed01, 0x0b01, 0x414c) == ALI_ROUTE_INVALID);
    assert(ali_decode_route(&r, 0, 0, 0xed00, 0x0501, 0x414c) == ALI_ROUTE_INVALID);
    assert(ali_decode_route(&r, 0, 0, 0xed00, 0x0b01, 0x4d54) == ALI_ROUTE_INVALID);
    return 0;
}
