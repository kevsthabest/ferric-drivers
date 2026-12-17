/* SPDX-License-Identifier: GPL-2.0-only
 * Include after the pinned TinySoundFont implementation. This is a bounded
 * software-synth transaction, not a rolling hardware DMA reservation.
 */
#ifndef FERRIC_TSF_TRANSACTION_H
#define FERRIC_TSF_TRANSACTION_H

#include <stdint.h>

enum { FERRIC_TSF_CHANNELS = 16, FERRIC_TSF_MAX_VOICES = 64,
       FERRIC_TSF_MAX_FRAMES = 256, FERRIC_TSF_MAX_EVENTS = 32 };

struct ferric_tsf_event { unsigned char status, a, b; };

struct ferric_tsf_transaction {
    tsf *live, *scratch;
    short pcm[FERRIC_TSF_MAX_FRAMES * 2];
    int held;
};

/* Must be called by the foreground owner before publication. The caller
 * keeps the bank, renderer, voice capacity and channel layout fixed. */
static int ferric_tsf_prepare(struct ferric_tsf_transaction *tx, tsf *live)
{
    if (!tx || tx->live || tx->scratch || !live || !live->voices ||
        live->voiceNum <= 0 || live->voiceNum > FERRIC_TSF_MAX_VOICES ||
        live->voiceNum != live->maxVoiceNum ||
        live->outputmode != TSF_STEREO_INTERLEAVED ||
        (live->channels && live->channels->channelNum > FERRIC_TSF_CHANNELS))
        return 0;
    tx->scratch = tsf_copy(live);
    if (!tx->scratch ||
        !tsf_set_max_voices(tx->scratch, live->voiceNum) ||
        !tsf_channel_init(tx->scratch, FERRIC_TSF_CHANNELS - 1) ||
        !tsf_channel_init(live, FERRIC_TSF_CHANNELS - 1)) {
        tsf_close(tx->scratch);
        tx->scratch = 0;
        return 0;
    }
    tx->live = live;
    return 1;
}

static void ferric_tsf_close(struct ferric_tsf_transaction *tx)
{
    tsf_close(tx->scratch);
    tx->live = tx->scratch = 0;
    tx->held = 0;
}

static void ferric_tsf_state(tsf *dst, const tsf *src)
{
    int i;
    /* Sample/preset tables and the precomputed curve arrays are immutable
     * during this contract. A voice's region pointer refers to shared data. */
    TSF_MEMCPY(dst->voices, src->voices, src->voiceNum * sizeof(*src->voices));
    /* Envelopes embed pointers to their renderer's convex table. Do not
     * publish a live pointer to a scratch instance that can be closed. */
    for (i = 0; i < src->voiceNum; ++i) {
        if (dst->voices[i].playingPreset == -1) continue;
        dst->voices[i].ampenv.convexTable = dst->convex_calculated_table;
        dst->voices[i].modenv.convexTable = dst->convex_calculated_table;
    }
    TSF_MEMCPY(dst->channels, src->channels, sizeof(*src->channels) +
        (FERRIC_TSF_CHANNELS - 1) * sizeof(struct tsf_channel));
    dst->voicePlayIndex = src->voicePlayIndex;
    dst->outSampleRate = src->outSampleRate;
    dst->globalGainDB = src->globalGainDB;
}

static int ferric_tsf_event_ok(const struct ferric_tsf_event *e)
{
    unsigned type = e->status & 240U;
    return !(e->a & 128U) && !(e->b & 128U) &&
        (type == 0x80 || type == 0x90 || type == 0xb0 ||
         type == 0xc0 || type == 0xd0 || type == 0xe0);
}

/* Privately render a bounded batch while its caller owns the synth and
 * event head. No publication happens here. */
static int ferric_tsf_stage(struct ferric_tsf_transaction *tx,
    const struct ferric_tsf_event *events, unsigned count, unsigned frames)
{
    unsigned i;
    tsf *live = tx->live, *work = tx->scratch;
    if (tx->held || !live || !work || !frames ||
        frames > FERRIC_TSF_MAX_FRAMES || count > FERRIC_TSF_MAX_EVENTS ||
        (count && !events) || live->presets != work->presets ||
        live->fontSamples != work->fontSamples || !live->voices ||
        live->voiceNum <= 0 || live->voiceNum != work->voiceNum ||
        live->voiceNum != live->maxVoiceNum || !live->channels ||
        live->channels->channelNum != FERRIC_TSF_CHANNELS ||
        live->outputmode != TSF_STEREO_INTERLEAVED)
        return 0;
    for (i = 0; i < count; ++i)
        if (!ferric_tsf_event_ok(&events[i])) return 0;
    ferric_tsf_state(work, live);
    for (i = 0; i < count; ++i) {
        unsigned ch = events[i].status & 15U;
        unsigned a = events[i].a, b = events[i].b;
        switch (events[i].status & 240U) {
        case 0x80: tsf_channel_note_off(work, ch, a); break;
        case 0x90: if (!tsf_channel_note_on(work, ch, a, b / 127.0f)) return 0; break;
        case 0xb0: tsf_channel_midi_control(work, ch, a, b); break;
        case 0xc0: tsf_channel_set_presetnumber(work, ch, a, ch == 9); break;
        case 0xd0: tsf_channel_set_pressure(work, ch, a / 127.0f); break;
        case 0xe0: tsf_channel_set_pitchwheel(work, ch, a | (b << 7)); break;
        }
    }
    tsf_render_short(work, tx->pcm, frames, 0);
    return 1;
}

/* Exact-or-zero route. Never pass legacy AU_writedata as copy_exact. */
static int ferric_tsf_render(struct ferric_tsf_transaction *tx,
    const struct ferric_tsf_event *events, unsigned count, unsigned frames,
    unsigned (*copy_exact)(void *, const short *, unsigned), void *context)
{
    unsigned copied;
    tsf *live = tx->live, *work = tx->scratch;
    if (!copy_exact || !ferric_tsf_stage(tx, events, count, frames)) return 0;
    copied = copy_exact(context, tx->pcm, frames);
    if (copied != frames) {
        if (copied) tx->held = 1; /* backend broke exact-or-zero promise */
        return 0;
    }
    ferric_tsf_state(live, work);
    return 1;
}

/* A 64-frame effect block divided only at the sink. Never replay the
 * synth with a different render length after a partial copy. */
enum { FERRIC_TSF_BLOCK_FRAMES = TSF_RENDER_EFFECTSAMPLEBLOCK };
enum ferric_tsf_result { FERRIC_TSF_HOLD = -1, FERRIC_TSF_WAIT = 0,
                         FERRIC_TSF_DONE = 1 };
struct ferric_tsf_owner { uint32_t generation, ticket; };
struct ferric_tsf_block {
    struct ferric_tsf_owner owner;
    unsigned submitted;
    int pending;
};
static int ferric_tsf_owner_is(struct ferric_tsf_owner a,
                               struct ferric_tsf_owner b)
{
    return a.generation && a.ticket && a.generation == b.generation &&
        a.ticket == b.ticket;
}

/* Owner must serialize the live synth and FIFO head. Generation is
 * non-reusable and zero on STOP. Ticket identifies the pinned complete
 * event batch; release that batch only after DONE. */
static int ferric_tsf_block_begin(struct ferric_tsf_transaction *tx,
    struct ferric_tsf_block *block, struct ferric_tsf_owner owner,
    const struct ferric_tsf_event *events, unsigned count)
{
    if (block->pending || !ferric_tsf_owner_is(owner, owner) ||
        (unsigned)FERRIC_TSF_BLOCK_FRAMES > (unsigned)FERRIC_TSF_MAX_FRAMES ||
        !ferric_tsf_stage(tx, events, count, FERRIC_TSF_BLOCK_FRAMES))
        return 0;
    block->owner = owner;
    block->submitted = 0;
    block->pending = 1;
    return 1;
}

static enum ferric_tsf_result ferric_tsf_block_service(
    struct ferric_tsf_transaction *tx, struct ferric_tsf_block *block,
    struct ferric_tsf_owner (*witness)(void *),
    unsigned (*copy_prefix)(void *, const short *, unsigned), void *context)
{
    unsigned room, copied;
    if (tx->held || !block->pending)
        return FERRIC_TSF_HOLD;
    if (!witness || !copy_prefix ||
        !ferric_tsf_owner_is(block->owner, witness(context)) ||
        block->submitted >= FERRIC_TSF_BLOCK_FRAMES)
        goto hold;
    room = FERRIC_TSF_BLOCK_FRAMES - block->submitted;
    copied = copy_prefix(context, tx->pcm + 2U * block->submitted, room);
    if (copied > room) goto hold;
    block->submitted += copied;
    if (!ferric_tsf_owner_is(block->owner, witness(context))) goto hold;
    if (block->submitted != FERRIC_TSF_BLOCK_FRAMES) return FERRIC_TSF_WAIT;
    ferric_tsf_state(tx->live, tx->scratch);
    block->pending = 0;
    return FERRIC_TSF_DONE;
hold:
    tx->held = 1;
    block->pending = 0;
    return FERRIC_TSF_HOLD;
}
#endif
