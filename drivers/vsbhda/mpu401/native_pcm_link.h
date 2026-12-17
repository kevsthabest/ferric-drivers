/* SPDX-License-Identifier: GPL-2.0-only
 * Offline coordinator wired to the real counted ALi source. Requires
 * one external, serialized, arbiter-owned slot per native ring.
 */
#ifndef FERRIC_NATIVE_MPU_PCM_LINK_H
#define FERRIC_NATIVE_MPU_PCM_LINK_H

struct ferric_mpu_pcm_link;

struct ferric_mpu_pcm_slot {
    struct ferric_mpu_pcm_link *owner;
    uint32_t generation;
};

struct ferric_mpu_pcm_link {
    struct ferric_tsf_transaction tx;
    struct ferric_tsf_block block;
    struct ferric_mpu_pcm_slot *slot;
    void *native;
    uint32_t generation, ticket;
    struct ferric_tsf_event events[FERRIC_TSF_MAX_EVENTS], frozen[FERRIC_TSF_MAX_EVENTS];
    unsigned head, count, frozen_count;
    unsigned busy, submitted;
    const short *sb;
    unsigned sb_frames;
    short mixed[FERRIC_TSF_BLOCK_FRAMES * 2];
};

/* This is a single-context, non-allocating submission coordinator. Start
 * and close remain foreground operations, not trap or IRQ operations. A
 * real caller would need to bind its unique slot and serialization to
 * the existing native producer; no production caller is installed. */
static int ferric_mpu_pcm_claim(struct ferric_mpu_pcm_link *l,
    struct ferric_mpu_pcm_slot *slot, void *native, uint32_t generation)
{
    if (l->slot || !slot || slot->owner || !l->tx.live || !l->tx.scratch || l->tx.held ||
        generation <= slot->generation || !ferric_native_selected(native))
        return 0;
    slot->owner = l;
    slot->generation = generation;
    l->slot = slot;
    l->generation = generation;
    l->native = native;
    return 1;
}

static void ferric_mpu_pcm_retire(struct ferric_mpu_pcm_link *l)
{
    if (l->slot && l->slot->owner == l && l->slot->generation == l->generation)
        l->slot->owner = 0;
    l->tx.held = 1;
    l->block.pending = 0;
    l->slot = 0;
    l->native = 0;
}

static int ferric_mpu_pcm_push(struct ferric_mpu_pcm_link *l,
    struct ferric_tsf_event event)
{
    unsigned tail;
    if (l->busy || l->tx.held || l->count == FERRIC_TSF_MAX_EVENTS ||
        !ferric_tsf_event_ok(&event))
        return 0;
    tail = (l->head + l->count) % FERRIC_TSF_MAX_EVENTS;
    l->events[tail] = event;
    ++l->count;
    return 1;
}

static struct ferric_tsf_owner ferric_mpu_pcm_witness(void *context)
{
    struct ferric_mpu_pcm_link *l = context;
    struct ferric_tsf_owner owner = {0, 0};
    struct audioout_info_s *aui = l->native;
    struct native_card *c;
    uint32_t running;
    if (!l->slot || l->slot->owner != l ||
        l->generation != l->slot->generation || !ferric_native_selected(aui))
        return owner;
    c = aui->card_private_data;
    if (!c || !c->adapter.started || c->adapter.stop_attempted ||
        c->lease.phase != ALI_ARMED)
        return owner;
    running = inpd(NATIVE_BASE + START);
    if (running == UINT32_MAX || !(running & 1U)) return owner;
    owner.generation = l->generation;
    owner.ticket = l->ticket;
    return owner;
}

static short ferric_mpu_pcm_mix(short sb, short midi)
{
    int v = (int)sb + midi;
    return (short)(v < -32768 ? -32768 : v > 32767 ? 32767 : v);
}

static unsigned ferric_mpu_pcm_copy(void *context, const short *pcm, unsigned frames)
{
    struct ferric_mpu_pcm_link *l = context;
    unsigned i;
    if (frames > l->sb_frames) frames = l->sb_frames;
    for (i = 0; i < 2U * frames; ++i) l->mixed[i] = ferric_mpu_pcm_mix(l->sb[i], pcm[i]);
    l->submitted = ferric_native_copy_prefix(l->native, l->mixed, frames);
    return l->submitted;
}

/* Perform at most one canonical submit attempt. SB already rendered this
 * call's input once; no SB queue, DSP state, mouse/timer or IRQ is touched.
 * The next call supplies fresh SB, even when the MIDI suffix survives. */
static enum ferric_tsf_result ferric_mpu_pcm_submit(
    struct ferric_mpu_pcm_link *l, const short *sb, unsigned frames,
    unsigned *copied)
{
    unsigned i;
    enum ferric_tsf_result result;
    struct ferric_tsf_owner owner;
    if (!copied || l->busy) return FERRIC_TSF_HOLD;
    *copied = 0;
    if (l->tx.held || !sb || !frames || frames > FERRIC_TSF_BLOCK_FRAMES)
        return FERRIC_TSF_HOLD;
    l->busy = 1;
    if (!l->block.pending) {
        if (l->ticket == UINT32_MAX) goto hold;
        ++l->ticket;
        owner = ferric_mpu_pcm_witness(l);
        if (!owner.generation) goto hold;
        l->frozen_count = l->count;
        for (i = 0; i < l->frozen_count; ++i)
            l->frozen[i] = l->events[(l->head + i) % FERRIC_TSF_MAX_EVENTS];
        if (!ferric_tsf_block_begin(&l->tx, &l->block, owner, l->frozen, l->frozen_count))
            goto hold;
    }
    l->sb = sb;
    l->sb_frames = frames;
    l->submitted = 0;
    result = ferric_tsf_block_service(&l->tx, &l->block,
                                      ferric_mpu_pcm_witness, ferric_mpu_pcm_copy, l);
    *copied = l->submitted;
    l->sb = 0;
    l->sb_frames = 0;
    if (result == FERRIC_TSF_DONE) {
        l->head = (l->head + l->frozen_count) % FERRIC_TSF_MAX_EVENTS;
        l->count -= l->frozen_count;
        l->frozen_count = 0;
    }
    l->busy = 0;
    return result;

hold:
    l->tx.held = 1;
    l->block.pending = 0;
    l->busy = 0;
    return FERRIC_TSF_HOLD;
}
#endif
