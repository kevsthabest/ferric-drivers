/* SPDX-License-Identifier: GPL-2.0-only */
#define main ferric_native_existing_tests
#include "test_native.c"
#undef main
#define TSF_IMPLEMENTATION
#include "TSF.H"
#include "mpu401/tsf_transaction.h"
#include "mpu401/native_pcm_link.h"

static tsf *midi_voice(const char *path)
{
    tsf *s = tsf_load_filename(path);
    assert(s);
    tsf_set_output(s, TSF_STEREO_INTERLEAVED, 48000, 0);
    assert(tsf_set_max_voices(s, 16) && tsf_channel_init(s, 15));
    return s;
}

static void put_space(struct audioout_info_s *a, unsigned frames)
{
    unsigned bytes = a->card_dmalastput + a->card_buffer_protection + frames * 4U;
    force_cursor = (int)((bytes % NATIVE_BYTES) / 4U);
}

int main(int argc, char **argv)
{
    struct audioout_info_s a;
    struct native_card c;
    struct ferric_mpu_pcm_slot slot = {0};
    static struct ferric_mpu_pcm_link link, other;
    struct ferric_tsf_event note = {0x90, 60, 100};
    struct ferric_tsf_event pan = {0xb0, 10, 0};
    struct ferric_tsf_event off = {0x80, 60, 0};
    unsigned accepted[] = {4, 0, 5, 55};
    short sb[2 * FERRIC_TSF_BLOCK_FRAMES], saved[2 * FERRIC_TSF_BLOCK_FRAMES];
    short midi[2 * FERRIC_TSF_BLOCK_FRAMES];
    static unsigned char wanted[NATIVE_BYTES];
    unsigned i, j, copied, put, nonzero = 0, cursor = 0, writes;
    tsf *live, *reference;
    assert(FERRIC_TSF_BLOCK_FRAMES == 64 && argc == 2);
    live = midi_voice(argv[1]);
    reference = midi_voice(argv[1]);
    assert(ferric_tsf_prepare(&link.tx, live));
    assert(ferric_tsf_prepare(&other.tx, reference));
    assert(tsf_channel_note_on(reference, 0, 60, 100 / 127.0f));
    tsf_channel_midi_control(reference, 0, 10, 0);
    tsf_render_short(reference, midi, FERRIC_TSF_BLOCK_FRAMES, 0);
    for (i = 0; i < 2 * FERRIC_TSF_BLOCK_FRAMES; ++i) nonzero |= (unsigned)midi[i];
    assert(nonzero);

    init(&a, &c);
    assert(native_detect(&a));
    memset(ringmem, 0xa5, sizeof(ringmem));
    memset(wanted, 0xa5, sizeof(wanted));
    assert(ferric_native_buffer(&a, 0x100000, ringmem, 4096, 2048));
    a.freq_card = 48000;
    a.sampleshift_card = 1;
    a.card_buffer_protection = 64;
    a.card_dmalastput = 4092;
    native_rate(&a);
    assert(ferric_native_arm(&a) == FERRIC_STARTED);
    /* Arm may initialize ring memory; preserve the actual baseline. */
    memcpy(wanted, ringmem, sizeof(wanted));
    writes = io_writes;

    assert(ferric_mpu_pcm_claim(&link, &slot, &a, 9));
    assert(!ferric_mpu_pcm_claim(&other, &slot, &a, 10));
    assert(ferric_mpu_pcm_push(&link, note));
    assert(ferric_mpu_pcm_push(&link, pan));
    for (i = 0; i < sizeof(accepted) / sizeof(accepted[0]); ++i) {
        enum ferric_tsf_result want = i == 3 ? FERRIC_TSF_DONE : FERRIC_TSF_WAIT;
        for (j = 0; j < sizeof(sb) / sizeof(sb[0]); ++j)
            sb[j] = (short)((j & 1U) ? -32000 + 211 * (int)i : 31900 - 203 * (int)i);
        memcpy(saved, sb, sizeof(sb));
        put = a.card_dmalastput;
        put_space(&a, accepted[i]);
        assert(ferric_mpu_pcm_submit(&link, sb, FERRIC_TSF_BLOCK_FRAMES, &copied) == want);
        assert(copied == accepted[i] && !memcmp(sb, saved, sizeof(sb)));
        for (j = 0; j < copied * 2U; ++j) {
            int sum = sb[j] + midi[2U * cursor + j];
            short clip = (short)(sum < -32768 ? -32768 : sum > 32767 ? 32767 : sum);
            memcpy(wanted + ((put + 2U * j) % NATIVE_BYTES), &clip, sizeof(clip));
        }
        cursor += copied;
        assert(a.card_dmalastput == (put + copied * 4U) % NATIVE_BYTES);
        assert(!memcmp(ringmem, wanted, sizeof(ringmem)) && io_writes == writes);
        if (i == 0) assert(ferric_mpu_pcm_push(&link, off)); /* after frozen snapshot */
        if (i < 3) {
            assert(!tsf_active_voice_count(live) && link.head == 0 && link.count == 3);
            assert(link.block.submitted == cursor);
        }
    }
    assert(cursor == FERRIC_TSF_BLOCK_FRAMES && link.head == 2 && link.count == 1);
    assert(tsf_active_voice_count(live) && live->channels->channels[0].midiPan == 0);

    /* The same accepted native voice-0 IRQ is still acknowledged once
     * through the ordinary adapter; the link emitted no IRQ or ACK. */
    assert(!native_interrupt(&c) && io_writes == writes);
    reg[0xb0/4] = 0x20; reg[0x98/4] = 5;
    assert(native_interrupt(&c) && reg[0x98/4] == 4);
    writes = io_writes;

    /* Stop during a later partial block: leave Note-Off pending, do not
     * publish scratch changes or submit any old suffix after restart. */
    put_space(&a, 3);
    assert(ferric_mpu_pcm_submit(&link, sb, 64, &copied) == FERRIC_TSF_WAIT && copied == 3);
    assert(link.head == 2 && link.count == 1 && link.block.submitted == 3);
    memcpy(wanted, ringmem, sizeof(wanted));
    put = a.card_dmalastput;
    reg[0x80/4] = 0;
    assert(ferric_mpu_pcm_submit(&link, sb, 64, &copied) == FERRIC_TSF_HOLD && !copied);
    assert(link.head == 2 && link.count == 1 && link.block.submitted == 3);
    assert(a.card_dmalastput == put && !memcmp(ringmem, wanted, sizeof(ringmem)));
    assert(io_writes == writes);
    ferric_mpu_pcm_retire(&link);
    assert(!ferric_mpu_pcm_claim(&other, &slot, &a, 9)); /* non-reusable generation */
    ferric_tsf_close(&link.tx);
    ferric_tsf_close(&other.tx);
    tsf_close(live);
    tsf_close(reference);
    puts("MPULINK: actual ALi counted ring with canonical TSF, fresh SB, FIFO once, and stop hold PASS");
    return 0;
}
