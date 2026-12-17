/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static unsigned allocations;
static void *checked_malloc(size_t n) { ++allocations; return malloc(n); }
static void *checked_realloc(void *p, size_t n) { ++allocations; return realloc(p, n); }
#define TSF_MALLOC checked_malloc
#define TSF_REALLOC checked_realloc
#define TSF_FREE free
#define TSF_IMPLEMENTATION
#include "TSF.H"
#include "tsf_transaction.h"

struct sink { unsigned count, calls; short pcm[2 * FERRIC_TSF_MAX_FRAMES]; };
static unsigned copy(void *ctx, const short *pcm, unsigned frames)
{
    struct sink *s = ctx;
    ++s->calls;
    memcpy(s->pcm, pcm, frames * 2 * sizeof(short));
    return s->count;
}

struct prefix_sink {
    struct ferric_tsf_owner owner;
    unsigned next, count, calls, alter;
    short pcm[2 * FERRIC_TSF_BLOCK_FRAMES];
};

static struct ferric_tsf_owner witness(void *ctx)
{
    struct prefix_sink *s = ctx;
    return s->owner;
}

static unsigned copy_prefix(void *ctx, const short *pcm, unsigned room)
{
    struct prefix_sink *s = ctx;
    unsigned n = s->next;
    ++s->calls;
    if (n > room) return n; /* poison: no bytes copied */
    memcpy(s->pcm + 2U * s->count, pcm, n * 2U * sizeof(short));
    s->count += n;
    if (s->alter) ++s->owner.generation;
    return n;
}

static tsf *canonical_voice(const char *path)
{
    tsf *s = tsf_load_filename(path);
    assert(s && s->presetNum == 1 && s->presets[0].regionNum == 1);
    s->presets[0].regions[0].ampenv.attack = 0.001f;
    s->presets[0].regions[0].vibLfoToPitch = 200;
    tsf_set_output(s, TSF_STEREO_INTERLEAVED, 48000, 0);
    assert(tsf_set_max_voices(s, 16));
    return s;
}

static void test_prefix(const char *path)
{
    struct ferric_tsf_transaction tx = {0};
    struct ferric_tsf_block block = {0};
    struct ferric_tsf_event note = {0x90, 60, 100}, pan = {0xb0, 10, 0};
    struct prefix_sink sink = {{7, 19}, 0, 0, 0, 0, {0}};
    short expected[2 * FERRIC_TSF_BLOCK_FRAMES], next[2 * FERRIC_TSF_BLOCK_FRAMES];
    unsigned steps[] = {1, 0, 7, 13, FERRIC_TSF_BLOCK_FRAMES - 21};
    unsigned i, j, mark, nonzero = 0;
    tsf *live = canonical_voice(path), *reference = canonical_voice(path);
    assert(ferric_tsf_prepare(&tx, live));
    assert(tsf_channel_init(reference, 15));

    assert(tsf_channel_note_on(reference, 0, 60, 100 / 127.0f));
    tsf_render_short(reference, expected, FERRIC_TSF_BLOCK_FRAMES, 0);
    mark = allocations;
    assert(ferric_tsf_block_begin(&tx, &block, sink.owner, &note, 1));
    assert(!ferric_tsf_block_begin(&tx, &block, sink.owner, &pan, 1));
    for (i = 0; i < sizeof(steps) / sizeof(steps[0]); ++i) {
        sink.next = steps[i];
        if (i + 1 < sizeof(steps) / sizeof(steps[0])) {
            assert(ferric_tsf_block_service(&tx, &block, witness, copy_prefix, &sink) ==
                   FERRIC_TSF_WAIT);
            assert(!tsf_active_voice_count(live) && !live->voicePlayIndex);
            assert(block.pending && block.submitted == sink.count);
        } else {
            assert(ferric_tsf_block_service(&tx, &block, witness, copy_prefix, &sink) ==
                   FERRIC_TSF_DONE);
        }
    }
    assert(sink.count == FERRIC_TSF_BLOCK_FRAMES && !block.pending);
    assert(memcmp(sink.pcm, expected, sizeof(expected)) == 0);
    assert(tsf_active_voice_count(live));
    for (j = 0; j < (unsigned)live->voiceNum; ++j)
        if (live->voices[j].playingPreset != -1) {
            assert(live->voices[j].ampenv.convexTable == live->convex_calculated_table);
            assert(live->voices[j].modenv.convexTable == live->convex_calculated_table);
        }

    /* A clean later ticket can change pan, but partial bytes must not
     * consume its controls, and STOP never resumes a stale suffix. */
    ++sink.owner.ticket;
    sink.count = 0;
    sink.next = 11;
    assert(ferric_tsf_block_begin(&tx, &block, sink.owner, &pan, 1));
    assert(ferric_tsf_block_service(&tx, &block, witness, copy_prefix, &sink) ==
           FERRIC_TSF_WAIT);
    assert(block.submitted == 11 && live->channels->channels[0].midiPan == 8192);
    sink.owner.generation = 0;
    j = sink.calls;
    assert(ferric_tsf_block_service(&tx, &block, witness, copy_prefix, &sink) ==
           FERRIC_TSF_HOLD);
    assert(tx.held && sink.calls == j && block.submitted == 11);
    assert(live->channels->channels[0].midiPan == 8192 && allocations == mark);
    ferric_tsf_close(&tx);

    /* Rendering live must remain correct after its scratch is freed. */
    tsf_render_short(live, next, FERRIC_TSF_BLOCK_FRAMES, 0);
    tsf_render_short(reference, expected, FERRIC_TSF_BLOCK_FRAMES, 0);
    assert(memcmp(next, expected, sizeof(next)) == 0);
    for (i = 0; i < 2U * FERRIC_TSF_BLOCK_FRAMES; ++i) nonzero |= (unsigned)next[i];
    assert(nonzero);

    /* Detect an epoch change observed inside the sink call, retaining the
     * actual submitted count but never publishing staged synth state. */
    sink.owner.generation = 15;
    sink.count = 0;
    sink.next = 7;
    sink.alter = 1;
    assert(ferric_tsf_prepare(&tx, live));
    mark = allocations;
    assert(ferric_tsf_block_begin(&tx, &block, sink.owner, &pan, 1));
    assert(ferric_tsf_block_service(&tx, &block, witness, copy_prefix, &sink) ==
           FERRIC_TSF_HOLD);
    assert(tx.held && block.submitted == 7 && sink.count == 7);
    assert(live->channels->channels[0].midiPan == 8192 && allocations == mark);
    ferric_tsf_close(&tx);

    sink.alter = 0;
    sink.next = FERRIC_TSF_BLOCK_FRAMES + 1U;
    assert(ferric_tsf_prepare(&tx, live));
    assert(ferric_tsf_block_begin(&tx, &block, sink.owner, &pan, 1));
    assert(ferric_tsf_block_service(&tx, &block, witness, copy_prefix, &sink) ==
           FERRIC_TSF_HOLD);
    assert(tx.held && block.submitted == 0);
    ferric_tsf_close(&tx);
    tsf_close(reference);
    tsf_close(live);
    puts("MPUTSF: canonical block arbitrary prefixes, lookup lifetime and stop/epoch HOLD PASS");
}

int main(int argc, char **argv)
{
    struct ferric_tsf_transaction tx = {0};
    struct sink blocked = {0}, accepted = {0}, partial = {0};
    struct ferric_tsf_event note[] = {{0x90, 60, 100}, {0xb0, 10, 0}};
    struct ferric_tsf_event off[] = {{0x80, 60, 0}};
    struct ferric_tsf_event bad = {0xf0, 0, 0};
    short expected[2 * FERRIC_TSF_MAX_FRAMES], advanced[2 * FERRIC_TSF_MAX_FRAMES];
    unsigned mark, i;
    int nonzero = 0;
    tsf *live, *reference;
    assert(argc == 2 && (live = tsf_load_filename(argv[1])) &&
           (reference = tsf_load_filename(argv[1])));
    tsf_set_output(live, TSF_STEREO_INTERLEAVED, 48000, 0);
    tsf_set_output(reference, TSF_STEREO_INTERLEAVED, 48000, 0);
    assert(tsf_set_max_voices(live, 16) && tsf_set_max_voices(reference, 16));
    assert(ferric_tsf_prepare(&tx, live));
    assert(tsf_channel_init(reference, 15));
    mark = allocations;
    assert(!ferric_tsf_render(&tx, &bad, 1, 256, copy, &blocked) && !blocked.calls);
    assert(!ferric_tsf_render(&tx, note, 2, 256, copy, &blocked) && blocked.calls == 1);
    assert(!tsf_active_voice_count(live) && !live->voicePlayIndex);
    assert(live->channels->channels[0].midiPan == 8192);
    accepted.count = 256;
    assert(ferric_tsf_render(&tx, note, 2, 256, copy, &accepted));
    assert(memcmp(blocked.pcm, accepted.pcm, sizeof(expected)) == 0);
    tsf_channel_note_on(reference, 0, 60, 100 / 127.0f);
    tsf_channel_midi_control(reference, 0, 10, 0);
    tsf_render_short(reference, expected, 256, 0);
    assert(memcmp(expected, accepted.pcm, sizeof(expected)) == 0);
    for (i = 0; i < 512; ++i) nonzero |= expected[i];
    assert(nonzero && live->channels->channels[0].midiPan == 0);
    assert(!ferric_tsf_render(&tx, off, 1, 256, copy, &blocked));
    assert(ferric_tsf_render(&tx, 0, 0, 256, copy, &accepted));
    tsf_render_short(reference, advanced, 256, 0);
    assert(memcmp(advanced, accepted.pcm, sizeof(advanced)) == 0);
    partial.count = 128;
    assert(!ferric_tsf_render(&tx, off, 1, 256, copy, &partial) && tx.held);
    assert(!ferric_tsf_render(&tx, 0, 0, 256, copy, &accepted) && accepted.calls == 2);
    tsf_render_short(live, expected, 256, 0);
    tsf_render_short(reference, advanced, 256, 0);
    assert(memcmp(expected, advanced, sizeof(expected)) == 0);
    assert(allocations == mark);
    ferric_tsf_close(&tx);
    tsf_close(reference);
    tsf_close(live);
    puts("MPUTSF: real TinySoundFont PCM, state publication, rollback and partial terminal hold PASS");
    test_prefix(argv[1]);
    return 0;
}
