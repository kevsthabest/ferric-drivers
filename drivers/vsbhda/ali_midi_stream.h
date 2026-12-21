/* SPDX-License-Identifier: GPL-2.0-only
 * Bounded channel-message parser for the ALi MIDI sink. VMPU still owns
 * port traps, UART responses and producer/consumer buffering.
 */
#ifndef FERRIC_ALI_MIDI_STREAM_H
#define FERRIC_ALI_MIDI_STREAM_H
#include <stdint.h>
struct ali_midi_stream { uint8_t op, got, first, sysex, sysex_pos; };
typedef void (*ali_midi_dispatch)(void *, unsigned, unsigned, unsigned);
static void ali_midi_feed(struct ali_midi_stream *s, uint8_t v,
                          ali_midi_dispatch dispatch, void *ctx)
{
    static const uint8_t gm_reset[] = {0x7e, 0x7f, 0x09, 0x01};
    if (v >= 0xf8) {
        if (v == 0xff) {
            static const struct ali_midi_stream empty = {0};
            *s = empty;
            dispatch(ctx, 0xff, 0, 0);
        }
        return; /* Other real-time bytes leave running status intact. */
    }
    if (v & 0x80) {
        if (v == 0xf7 && s->sysex && s->sysex_pos == sizeof gm_reset)
            dispatch(ctx, 0xff, 0, 0);
        s->got = 0;
        s->op = v < 0xf0 ? v : 0;
        s->sysex = v == 0xf0;
        s->sysex_pos = 0;
        return;
    }
    if (s->sysex) {
        if (s->sysex_pos < sizeof gm_reset && gm_reset[s->sysex_pos] == v)
            ++s->sysex_pos;
        else
            s->sysex_pos = sizeof gm_reset + 1;
    } else if (s->op) {
        unsigned kind = s->op >> 4;
        if (kind == 0xc || kind == 0xd) dispatch(ctx, s->op, v, 0);
        else if (!s->got) { s->first = v; s->got = 1; }
        else { dispatch(ctx, s->op, s->first, v); s->got = 0; }
    }
}
#endif
