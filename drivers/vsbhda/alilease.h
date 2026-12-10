/* SPDX-License-Identifier: GPL-2.0-only
 * VSBHDA standalone consumer policy, independent of DPMI and port I/O.
 * Internal model, NOT a DOS wire ABI. The native adapter is not wired yet.
 * Invoke serialized. Receipt fields must come from a reviewed provider.
 */
#ifndef ALILEASE_H
#define ALILEASE_H
#include <stdint.h>
#define ALI_DMA_LAST 0x3fffffffUL
enum ali_phase { ALI_EMPTY, ALI_BOUND, ALI_ARMED, ALI_RELEASED };
enum {
    ALI_PLAYBACK = 1, ALI_CODEC_ONLY = 2,
    ALI_STOP_VOICE_IDLE = 1, ALI_STOP_MASTER_OFF = 2,
    ALI_STOP_IRQ_MASKED = 4, ALI_STOP_DMA_DRAINED = 8,
    ALI_STOP_ALL = 15
};
struct ali_grant {
    uint32_t ticket;      /* Non-reused in this boot, issued by provider. */
    uint32_t id;          /* Vendor/device dword. */
    uint16_t port, bdf;
    uint8_t revision, irq, voice, kind;
};
struct ali_ring {
    uint32_t start, bytes, period, last_routed_byte;
    uint8_t pinned, irq_handler_ready;
};
struct ali_stop {
    uint32_t ticket, start, bytes;
    uint8_t evidence;
};
struct ali_lease {
    enum ali_phase phase;
    struct ali_grant grant;
    struct ali_ring ring;
};
static int ali_exact_grant(const struct ali_grant *g)
{
    return g && g->kind == ALI_PLAYBACK && g->ticket != 0 &&
           g->id == 0x545110b9UL && g->bdf == (6U << 3) &&
           g->port >= 0x1000 && g->port <= 0xfe00 && !(g->port & 255U) &&
           g->revision == 1 && g->irq == 11 && g->voice == 0;
}
static int ali_bind(struct ali_lease *l, const struct ali_grant *g,
                    const struct ali_ring *r)
{
    uint32_t limit;
    if (!l || !g || !r)
        return 0;
    limit = r->last_routed_byte < ALI_DMA_LAST ?
            r->last_routed_byte : ALI_DMA_LAST;
    if (l->phase != ALI_EMPTY || !ali_exact_grant(g) ||
        r->pinned != 1 || r->irq_handler_ready != 1 ||
        !r->period || r->period > 65536UL || (r->period & 3U) ||
        r->bytes != 2UL * r->period || r->start < 0x1000UL || (r->start & 3U) ||
        r->start > limit || r->bytes - 1UL > limit - r->start)
        return 0;
    l->grant = *g;
    l->ring = *r;
    l->phase = ALI_BOUND;
    return 1;
}
/* Consume admission before the first possibly mutating launch call. A
 * timed-out call is still armed; no retry and no implicit DMA release. */
static int ali_begin_arm(struct ali_lease *l, const struct ali_grant *fresh)
{
    const struct ali_grant *g;
    if (!l || !fresh)
        return 0;
    g = &l->grant;
    if (l->phase != ALI_BOUND || !ali_exact_grant(fresh) ||
        fresh->ticket != g->ticket || fresh->port != g->port)
        return 0;
    l->phase = ALI_ARMED;
    return 1;
}
/* Trusted provider evidence must describe this exact retained ring. An
 * empty/partial receipt never authorizes unpin or IRQ-handler removal. */
static int ali_accept_stop(struct ali_lease *l, const struct ali_stop *s)
{
    if (!l || !s || l->phase != ALI_ARMED || s->ticket != l->grant.ticket ||
        s->start != l->ring.start || s->bytes != l->ring.bytes ||
        s->evidence != ALI_STOP_ALL)
        return 0;
    l->phase = ALI_RELEASED;
    return 1;
}
/* Only authorize freeing DMA buffers / unhooking IRQ after verified stop. */
static int ali_can_release_resources(const struct ali_lease *l)
{
    return l != 0 && (l->phase == ALI_EMPTY || l->phase == ALI_RELEASED);
}
#endif
