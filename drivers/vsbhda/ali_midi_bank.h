/* SPDX-License-Identifier: GPL-2.0-only
 * Integer wavetable data and note mapping ported from Ferric-DOS's prior
 * ALi path (055a4bc674845b533f3613c5cbed68d6de8eb0f3, ali5451.rs/sb_opl.rs).
 * These helpers make no device or DOS calls.
 */
#ifndef FERRIC_ALI_MIDI_BANK_H
#define FERRIC_ALI_MIDI_BANK_H
#include <stdint.h>
#define ALI_BUILTIN_WAVES 8U
#define ALI_BUILTIN_FRAMES 256U
#define ALI_BUILTIN_STRIDE 512U
#define ALI_BUILTIN_BYTES (ALI_BUILTIN_WAVES * ALI_BUILTIN_STRIDE)

static int32_t ali_banked_sin(unsigned phase)
{
    static const int16_t q[65] = {
        0, 295, 589, 883, 1176, 1469, 1761, 2051,
        2341, 2629, 2915, 3200, 3483, 3763, 4042, 4318,
        4592, 4863, 5131, 5396, 5658, 5916, 6171, 6423,
        6670, 6913, 7153, 7388, 7618, 7844, 8065, 8282,
        8493, 8699, 8900, 9095, 9285, 9469, 9647, 9820,
        9987, 10147, 10302, 10450, 10592, 10727, 10856, 10979,
        11095, 11204, 11306, 11402, 11491, 11573, 11648, 11716,
        11777, 11831, 11878, 11918, 11951, 11977, 11995, 12007,
        12000
    };
    unsigned i = phase & 63U;
    switch ((phase >> 6) & 3U) {
    case 0: return q[i];
    case 1: return q[64-i];
    case 2: return -q[i];
    default: return -q[64-i];
    }
}
static int32_t ali_floor_div(int32_t v, int32_t positive)
{
    /* Match the old signed right shifts independently of compiler rules. */
    return v / positive - (v < 0 && v % positive != 0);
}
static int32_t ali_bank_clamp(int32_t v, int32_t min, int32_t max)
{
    return v < min ? min : v > max ? max : v;
}
/* Must only be called before any hardware voice can fetch the bank. */
static int ali_builtin_bank(volatile uint8_t *out, unsigned bytes)
{
    unsigned w, i;
    uint32_t lfsr = 0xace1beefUL;
    if (!out || bytes < ALI_BUILTIN_BYTES) return 0;
    for (w = 0; w < ALI_BUILTIN_WAVES; ++w)
        for (i = 0; i < ALI_BUILTIN_FRAMES; ++i) {
            int32_t s1 = ali_banked_sin(i), s2 = ali_banked_sin(i*2);
            int32_t s3 = ali_banked_sin(i*3), s4 = ali_banked_sin(i*4);
            int32_t s6 = ali_banked_sin(i*6), s;
            uint16_t pcm;
            unsigned off = w * ALI_BUILTIN_STRIDE + i * 2;
            switch (w) {
            case 0: s = (s1*5 + s2*3 + s3*2 + s4) / 10; break;
            case 1: s = (s1*4 + s2*3 + s3*2 + s4*2 + s6) / 11; break;
            case 2: s = (((int32_t)i - 128)*70 + s1 + ali_floor_div(s2,2)) / 2; break;
            case 3: s = (s1*6 - s2*3 + s3*2 - s4) / 9; break;
            case 4: s = (s1*4 + s2*3 + s3*3 + s4*2) / 11; break;
            case 5: s = (s1*7 + s2) / 8; break;
            case 6: s = ((i < 77 ? 16000L : -16000L) + s1) / 3; break;
            default:
                lfsr = (lfsr >> 1) |
                       (((lfsr ^ (lfsr >> 2) ^ (lfsr >> 3) ^ (lfsr >> 5)) & 1UL) << 31);
                s = ali_bank_clamp((int32_t)(lfsr & 0x3fffUL) - 8192 +
                                  ali_floor_div(s1,2), -12000, 12000);
                break;
            }
            pcm = (uint16_t)ali_bank_clamp(s,-14000,14000);
            out[off] = (uint8_t)pcm;
            out[off+1] = (uint8_t)(pcm >> 8);
        }
    return 1;
}
static unsigned ali_builtin_wave(unsigned percussion, unsigned program)
{
    if (percussion) return 7;
    if (program < 16) return 0;
    if (program < 24) return 1;
    if (program < 40) return 2;
    if (program < 56) return 3;
    if (program < 72) return 4;
    if (program < 80) return 5;
    if (program >= 88 && program < 96) return 3;
    return 6;
}
static uint16_t ali_builtin_delta(unsigned note, unsigned bend14, unsigned percussion)
{
    static const uint32_t hz[12] = {
        8372,8870,9397,9956,10548,11175,11840,12544,13290,14080,14917,15804
    };
    unsigned octave;
    uint32_t f, wanted;
    int32_t shifted;
    note = note > 127 ? 127 : note;
    if (percussion) {
        note = note < 35 ? 48 : note > 71 ? 84 : note + 13;
        bend14 = 8192;
    }
    if (bend14 > 16383) bend14 = 16383;
    octave = note / 12;
    f = hz[note % 12];
    f = octave >= 6 ? f << (octave - 6) : f >> (6 - octave);
    shifted = (int32_t)f + ali_floor_div((int32_t)f * ((int32_t)bend14 - 8192),65536);
    wanted = (uint32_t)(shifted < 16 ? 16 : shifted) * 4096UL / 3000UL;
    return (uint16_t)(wanted < 1 ? 1 : wanted > 65535UL ? 65535UL : wanted);
}
#endif
