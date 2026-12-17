/* SPDX-License-Identifier: GPL-2.0-only
 * Include after the pinned TinySoundFont implementation. This is a bounded
 * software-synth transaction, not a rolling hardware DMA reservation.
 */
#ifndef FERRIC_TSF_TRANSACTION_H
#define FERRIC_TSF_TRANSACTION_H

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
    /* Sample/preset tables and the precomputed curve arrays are immutable
     * during this contract. A voice's region pointer refers to shared data. */
    TSF_MEMCPY(dst->voices, src->voices, src->voiceNum * sizeof(*src->voices));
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

/* Caller serializes the real synth with the port producer and immobilizes
 * this bounded event batch. Its parser/queue publishes consumption only
 * on a true return. copy_exact must independently qualify ownership and
 * an exact-or-zero PCM commit; do NOT use legacy AU_writedata for this. */
static int ferric_tsf_render(struct ferric_tsf_transaction *tx,
    const struct ferric_tsf_event *events, unsigned count, unsigned frames,
    unsigned (*copy_exact)(void *, const short *, unsigned), void *context)
{
    unsigned i, copied;
    tsf *live = tx->live, *work = tx->scratch;
    if (tx->held || !copy_exact || !live || !work || !frames ||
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
    copied = copy_exact(context, tx->pcm, frames);
    if (copied != frames) {
        if (copied) tx->held = 1; /* backend broke exact-or-zero promise */
        return 0;
    }
    ferric_tsf_state(live, work);
    return 1;
}
#endif
