/* SPDX-License-Identifier: GPL-2.0-only
 * Offline General MIDI event + sample voice policy. No port I/O here.
 * Existing VMPU owns byte parsing; the backend owns pinned sample data.
 */
#ifndef FERRIC_ALI_MIDI_POLICY_H
#define FERRIC_ALI_MIDI_POLICY_H
#include <stdint.h>

#define ALI_MIDI_VOICES 31
#define ALI_MIDI_LAYERS 8
enum ali_midi_state { AM_FREE, AM_KEY, AM_SUSTAIN, AM_RELEASE };
struct ali_midi_channel {
    uint16_t bend;
    uint8_t program, bank_ms, bank_ls, volume, expression, pan, sustain;
};
struct ali_midi_voice {
    uint16_t age;
    uint8_t state, channel, key;
};
struct ali_midi {
    struct ali_midi_channel channels[16];
    struct ali_midi_voice voices[ALI_MIDI_VOICES];
    uint32_t admitted; /* Bit 0 is never allocated; clear special-use channels. */
    uint8_t held;
};
struct ali_midi_ops {
    /* Resolve zero or more pinned sample layers; negative means refusal. */
    int (*layers)(void *, unsigned bank, unsigned program, unsigned key,
                  unsigned velocity, uint16_t out[ALI_MIDI_LAYERS]);
    int (*start)(void *, unsigned hardware_voice, uint16_t region,
                 unsigned key, unsigned velocity, const struct ali_midi_channel *);
    int (*release)(void *, unsigned hardware_voice);
    int (*stop)(void *, unsigned hardware_voice);
    int (*controls)(void *, unsigned hardware_voice, const struct ali_midi_channel *);
};
static void ali_midi_defaults(struct ali_midi_channel *c)
{
    c->bend = 8192;
    c->volume = 100;
    c->expression = 127;
    c->pan = 64;
    c->sustain = 0;
}
static void ali_midi_init(struct ali_midi *m, uint32_t admitted)
{
    static const struct ali_midi empty = {0};
    unsigned i;
    *m = empty;
    m->admitted = admitted & ~1UL;
    for (i = 0; i < 16; ++i) ali_midi_defaults(&m->channels[i]);
}
static int ali_midi_hold(struct ali_midi *m) { m->held = 1; return 0; }

/* Called only after a backend has confirmed this release tail is idle.
 * This gives back a channel, never authority to free sample DMA memory. */
static int ali_midi_reap(struct ali_midi *m, unsigned v)
{
    if (!m || m->held || !v || v > ALI_MIDI_VOICES ||
        m->voices[v-1].state != AM_RELEASE) return 0;
    m->voices[v-1].state = AM_FREE;
    return 1;
}
static unsigned ali_midi_choose(const struct ali_midi *m, uint32_t exclude)
{
    unsigned i, best = ALI_MIDI_VOICES;
    for (i = 0; i < ALI_MIDI_VOICES; ++i) {
        const struct ali_midi_voice *v = &m->voices[i];
        if (!(m->admitted & (1UL << (i+1))) || (exclude & (1UL << i))) continue;
        if (v->state == AM_FREE) return i;
        if (best == ALI_MIDI_VOICES || v->state > m->voices[best].state ||
            (v->state == m->voices[best].state && v->age > m->voices[best].age))
            best = i;
    }
    return best;
}
static int ali_midi_release_voice(struct ali_midi *m, const struct ali_midi_ops *ops,
                                  void *ctx, unsigned i)
{
    if (ops->release(ctx, i+1) != 1) return ali_midi_hold(m);
    m->voices[i].state = AM_RELEASE;
    return 1;
}

/* Event op is a full status byte 80..EF. Validate before any callback.
 * Once an issued command cannot be confirmed, hold globally, with no retries. */
static int ali_midi_event(struct ali_midi *m, const struct ali_midi_ops *ops,
                          void *ctx, unsigned op, unsigned a, unsigned b)
{
    unsigned i, ch = op & 15U, kind = op & 0xf0U;
    struct ali_midi_channel *c;
    int refresh = 0, lift = 0, all_off = 0, kill = 0;
    if (!m || m->held || !ops || !ops->layers || !ops->start || !ops->release ||
        !ops->stop || !ops->controls || a > 127 || b > 127 ||
        op < 0x80 || op > 0xef) return 0;
    c = &m->channels[ch];
    if (kind == 0x90 && b) {
        uint16_t ids[ALI_MIDI_LAYERS];
        uint32_t used = 0;
        unsigned bank = ch == 9 ? 0x4000U : ((unsigned)c->bank_ms << 7) | c->bank_ls;
        int k, n = ops->layers(ctx, bank, c->program, a, b, ids);
        unsigned slots = 0;
        for (i = 1; i <= ALI_MIDI_VOICES; ++i)
            if (m->admitted & (1UL << i)) ++slots;
        if (n < 0 || n > ALI_MIDI_LAYERS || (unsigned)n > slots) return 0;
        for (i = 0; i < ALI_MIDI_VOICES; ++i)
            if (m->voices[i].age != UINT16_MAX) ++m->voices[i].age;
        for (k = 0; k < n; ++k) {
            struct ali_midi_voice *v;
            i = ali_midi_choose(m, used);
            if (i == ALI_MIDI_VOICES) return ali_midi_hold(m);
            used |= 1UL << i;
            v = &m->voices[i];
            if (v->state != AM_FREE && ops->stop(ctx, i+1) != 1)
                return ali_midi_hold(m);
            if (ops->start(ctx, i+1, ids[k], a, b, c) != 1)
                return ali_midi_hold(m);
            v->age = 0; v->state = AM_KEY; v->channel = (uint8_t)ch; v->key = (uint8_t)a;
        }
        return 1;
    }
    if (kind == 0xc0) { c->program = (uint8_t)a; return 1; }
    if (kind == 0xe0) { c->bend = (uint16_t)((b << 7) | a); refresh = 1; }
    if (kind == 0xb0) {
        switch (a) {
        case 0: c->bank_ms = (uint8_t)b; return 1;
        case 32: c->bank_ls = (uint8_t)b; return 1;
        case 7: c->volume = (uint8_t)b; refresh = 1; break;
        case 10: c->pan = (uint8_t)b; refresh = 1; break;
        case 11: c->expression = (uint8_t)b; refresh = 1; break;
        case 64: lift = c->sustain && b < 64; c->sustain = b >= 64; break;
        case 120: kill = 1; break;
        case 121: lift = c->sustain; c->sustain = 0; c->bend = 8192;
                  c->expression = 127; refresh = 1; break;
        case 123: all_off = 1; break;
        default: return 0; /* Caller reports unsupported controls in review. */
        }
    }
    if (kind == 0xa0 || kind == 0xd0) return 0;
    for (i = 0; i < ALI_MIDI_VOICES; ++i) {
        struct ali_midi_voice *v = &m->voices[i];
        if (v->channel != ch || v->state == AM_FREE) continue;
        if (kill) {
            if (ops->stop(ctx, i+1) != 1) return ali_midi_hold(m);
            v->state = AM_FREE;
            continue;
        }
        if (v->state == AM_KEY && (all_off ||
            ((kind == 0x80 || kind == 0x90) && v->key == a))) {
            if (c->sustain) v->state = AM_SUSTAIN;
            else if (!ali_midi_release_voice(m, ops, ctx, i)) return 0;
        }
        if (lift && v->state == AM_SUSTAIN &&
            !ali_midi_release_voice(m, ops, ctx, i)) return 0;
        if (refresh && ops->controls(ctx, i+1, c) != 1)
            return ali_midi_hold(m);
    }
    return 1;
}
#endif
