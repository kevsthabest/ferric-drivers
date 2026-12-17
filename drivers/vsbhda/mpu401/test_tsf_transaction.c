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
    return 0;
}
