/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include "alilease.h"

static const struct ali_grant grant = {
    42, 0x545110b9UL, 0xed00, 6U << 3, 1, 11, 0, ALI_PLAYBACK
};
static const struct ali_ring ring = { 0x200000UL, 4096, 2048, 0x200fffUL, 1, 1 };

static void refuse_without_publication(void)
{
    struct ali_lease l = { 0 };
    struct ali_grant g = grant;
    struct ali_ring r = ring;
    g.kind = ALI_CODEC_ONLY;
    assert(!ali_bind(&l, &g, &r));
    g = grant; g.ticket = 0;
    assert(!ali_bind(&l, &g, &r));
    g = grant; g.bdf++;
    assert(!ali_bind(&l, &g, &r));
    g = grant; g.port |= 1;
    assert(!ali_bind(&l, &g, &r));
    g = grant; g.irq = 5;
    assert(!ali_bind(&l, &g, &r));
    r.pinned = 0;
    assert(!ali_bind(&l, &grant, &r));
    r = ring; r.irq_handler_ready = 0;
    assert(!ali_bind(&l, &grant, &r));
    r = ring; r.last_routed_byte--;
    assert(!ali_bind(&l, &grant, &r));
    r = ring; r.start = 0xfffffff0UL; r.last_routed_byte = 0xffffffffUL;
    assert(!ali_bind(&l, &grant, &r));
    r = ring; r.period++;
    assert(!ali_bind(&l, &grant, &r));
    assert(l.phase == ALI_EMPTY && l.grant.ticket == 0);
}

static void enforces_30_bit_hardware_ceiling(void)
{
    struct ali_lease l = { 0 };
    struct ali_ring r = ring;
    r.last_routed_byte = 0xffffffffUL; /* Witness cannot widen the silicon limit. */
    r.start = 0x40000000UL;
    assert(!ali_bind(&l, &grant, &r));
    r.start = 0x3ffff004UL;
    assert(!ali_bind(&l, &grant, &r));
    r.start = 0x3ffff000UL; /* The last byte is exactly inside the aperture. */
    assert(ali_bind(&l, &grant, &r));
}

static void exact_single_use_handoff(void)
{
    struct ali_lease l = { 0 };
    struct ali_grant fresh = grant;
    struct ali_stop receipt = { 42, 0x200000UL, 4096, ALI_STOP_ALL };
    unsigned bit;
    assert(!ali_begin_arm(&l, &fresh));
    assert(!ali_accept_stop(&l, &receipt));
    assert(ali_can_release_resources(&l));
    assert(ali_bind(&l, &grant, &ring));
    assert(!ali_can_release_resources(&l));
    assert(!ali_bind(&l, &grant, &ring));
    assert(!ali_accept_stop(&l, &receipt));
    fresh.ticket++;
    assert(!ali_begin_arm(&l, &fresh));
    fresh = grant; fresh.port += 256;
    assert(!ali_begin_arm(&l, &fresh));
    assert(ali_begin_arm(&l, &grant));
    assert(!ali_can_release_resources(&l));
    assert(!ali_begin_arm(&l, &grant));
    for (bit = 1; bit <= ALI_STOP_DMA_DRAINED; bit <<= 1) {
        receipt.evidence = ALI_STOP_ALL ^ bit;
        assert(!ali_accept_stop(&l, &receipt));
        assert(!ali_can_release_resources(&l));
    }
    receipt.evidence = ALI_STOP_ALL; receipt.start += 4;
    assert(!ali_accept_stop(&l, &receipt));
    receipt.start = ring.start; receipt.ticket++;
    assert(!ali_accept_stop(&l, &receipt));
    receipt.ticket = grant.ticket;
    assert(l.phase == ALI_ARMED);
    assert(!ali_can_release_resources(&l));
    assert(ali_accept_stop(&l, &receipt));
    assert(ali_can_release_resources(&l));
    assert(!ali_accept_stop(&l, &receipt));
    assert(!ali_bind(&l, &grant, &ring));
    assert(!ali_can_release_resources(0));
}

int main(void)
{
    refuse_without_publication();
    enforces_30_bit_hardware_ceiling();
    exact_single_use_handoff();
    return 0;
}
