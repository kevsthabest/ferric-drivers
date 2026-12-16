/* SPDX-License-Identifier: GPL-2.0-only
 * Host-only contract model. This does not observe, reserve, or write ALi DMA.
 * The real backend must guarantee an exact frame reservation, and the
 * renderer must not mutate committed synth state before successful commit.
 */
#ifndef FERRIC_NATIVE_FRAME_CONTRACT_H
#define FERRIC_NATIVE_FRAME_CONTRACT_H
#include <stdint.h>
#include <stdbool.h>

struct ferric_frame_contract {
    uint32_t epoch, last_ticket, active_ticket, verified_frames;
    unsigned reserved;
    bool hold;
};

static unsigned ferric_frame_reserve(struct ferric_frame_contract *c,
    uint32_t epoch, uint32_t ticket, bool playing, bool raw_cursor_valid,
    bool no_lap, unsigned requested, unsigned verified_room)
{
    unsigned count;
    if (c->hold || c->reserved || epoch!=c->epoch || ticket<=c->last_ticket ||
        !playing || !raw_cursor_valid || !no_lap || requested>512 ||
        verified_room>512 || !requested || !verified_room) return 0;
    count = requested<verified_room ? requested : verified_room;
    c->active_ticket = c->last_ticket = ticket;
    c->reserved = count;
    return count;
}

static bool ferric_frame_commit(struct ferric_frame_contract *c,
    uint32_t epoch, uint32_t ticket, bool still_owned, unsigned copied)
{
    if (c->hold || !c->reserved || c->active_ticket!=ticket) return false;
    if (epoch!=c->epoch || !still_owned || (copied && copied!=c->reserved) ||
        copied>UINT32_MAX-c->verified_frames) {
        /* A partial/cross-generation write violates the exact-reservation
         * promise. It may already have changed physical PCM; it is not
         * safe to commit synth state or silently retry in that session. */
        c->reserved = 0;
        c->hold = true;
        return false;
    }
    c->reserved = 0;
    if (!copied) return false; /* cancellation: no MIDI time or state committed */
    c->verified_frames += copied;
    return true;
}
#endif
