/* SPDX-License-Identifier: GPL-2.0-only */
#include "intelligent.h"
#include <string.h>

enum { NO_TRACK = 0xff, ACK = 0xfe, END_TRACK = 0xfc };

void mpu401_init(struct mpu401 *m, mpu401_sink sink, void *context)
{
    memset(m,0,sizeof(*m));
    m->offered = m->receive = NO_TRACK;
    m->tempo = 100;
    m->timebase = 120;
    m->sink = sink;
    m->context = context;
}

static void reply(struct mpu401 *m, uint8_t value)
{
    m->fifo[(m->head + m->count) & 15u] = value;
    ++m->count;
}

uint8_t mpu401_status(const struct mpu401 *m)
{
    return (uint8_t)(0x3fu | (m->count >= 15 ? 0x40u : 0) |
                     (!m->count ? 0x80u : 0));
}

uint8_t mpu401_read(struct mpu401 *m)
{
    uint8_t b;
    uint16_t tag;
    if (!m->count) return 0xff;
    b = m->fifo[m->head];
    tag = m->requests & (1u << m->head);
    m->requests &= (uint16_t)~tag;
    m->head = (m->head + 1u) & 15u;
    --m->count;
    if (tag && m->offered != NO_TRACK) {
        m->receive = m->offered;
        m->offered = NO_TRACK;
        m->used = m->length = 0;
    }
    return b;
}

static void clear_playback(struct mpu401 *m)
{
    memset(m->track,0,sizeof(m->track));
    m->head = m->count = m->used = m->length = m->cursor = 0;
    m->requests = 0;
    m->phase = 0;
    m->offered = m->receive = NO_TRACK;
}

static void track_request(struct mpu401 *m)
{
    unsigned i;
    if (!m->playing || m->offered != NO_TRACK || m->receive != NO_TRACK ||
        m->count == 16 || !m->active)
        return;
    for (i = 0; i < 8; ++i) {
        unsigned candidate = (m->cursor + i) & 7u;
        if ((m->active & (1u << candidate)) && !m->track[candidate].count) {
            m->offered = (uint8_t)candidate;
            m->cursor = (uint8_t)((candidate + 1u) & 7u);
            m->requests |= (uint16_t)(1u << ((m->head + m->count) & 15u));
            reply(m,(uint8_t)(0xf0u + candidate));
            return;
        }
    }
}

int mpu401_command(struct mpu401 *m, uint8_t cmd)
{
    uint8_t result = 0;
    unsigned response = 1;
    if (cmd == 0xff) {
        mpu401_init(m,m->sink,m->context);
        reply(m,ACK);
        return 1;
    }
    if (m->uart || m->argument || m->direct_command || m->count >= 15) return 0;
    switch (cmd) {
    case 0x04: /* stop internal playback */
        m->playing = 0;
        clear_playback(m);
        break;
    case 0x08: /* start with the active tracks configured by EC */
        if (m->playing || !m->selected) return 0;
        clear_playback(m);
        m->active = m->selected;
        m->playing = 1;
        break;
    case 0x3f:
        clear_playback(m);
        m->playing = 0;
        m->uart = 1;
        break;
    case 0xac: result = 0x15; response = 2; break;
    case 0xad: result = 0x01; response = 2; break;
    case 0xaf: result = m->tempo; response = 2; break;
    case 0xc2: case 0xc3: case 0xc4: case 0xc5:
    case 0xc6: case 0xc7: case 0xc8:
        m->timebase = (uint8_t)((cmd - 0xc0u) * 24u);
        break;
    case 0xd0: case 0xd1: case 0xd2: case 0xd3:
    case 0xd4: case 0xd5: case 0xd6: case 0xd7: case 0xdf:
        m->direct_command = cmd;
        m->direct_count = m->direct_length = 0;
        break;
    case 0xe0: case 0xec:
        m->argument = cmd;
        break;
    default:
        return 0;
    }
    reply(m,ACK);
    if (response == 2) reply(m,result);
    track_request(m);
    return 1;
}

unsigned mpu401_advance_us(struct mpu401 *m, uint32_t elapsed_us)
{
    /* A quarter note is 60,000,000 microseconds at one BPM.
     * Reject oversized spans without advancing state; the caller must
     * supply chronological slices. At maximum tempo/timebase one call
     * performs at most 82 ticks, including carried fractional phase. */
    unsigned ticks = 0;
    uint64_t phase;
    if (elapsed_us > MPU401_MAX_STEP_US || !m->playing) return 0;
    phase = m->phase + (uint64_t)elapsed_us * m->tempo * m->timebase;
    while (phase >= 60000000UL && m->playing) {
        phase -= 60000000UL;
        mpu401_tick(m);
        ++ticks;
    }
    m->phase = m->playing ? (uint32_t)phase : 0;
    return ticks;
}

void mpu401_tick(struct mpu401 *m)
{
    unsigned i;
    if (!m->playing) return;
    for (i = 0; i < 8; ++i) {
        struct mpu401_track *t = &m->track[i];
        if (!(m->active & (1u << i)) || !t->count) continue;
        if (t->delay && --t->delay) continue;
        if (t->midi[0] == END_TRACK) {
            m->active &= (uint8_t)~(1u << i);
            t->count = 0;
        } else if (m->sink && m->sink(m->context,t->midi,t->count))
            t->count = 0;
    }
    if (!m->active && m->count < 16) {
        reply(m,END_TRACK);
        m->playing = 0;
    }
    track_request(m);
}

static uint8_t channel_length(uint8_t status)
{
    return (status & 0xe0u) == 0xc0u ? 2u : 3u;
}

static int direct_data(struct mpu401 *m, uint8_t value)
{
    unsigned count = m->direct_count, length = m->direct_length;
    unsigned track = m->direct_command & 7u;
    int system = m->direct_command == 0xdf, done;
    if (!count) {
        if (system) {
            switch (value) {
            case 0xf0: length = 0; break; /* terminates on EOX */
            case 0xf1: case 0xf3: length = 2; break;
            case 0xf2: length = 3; break;
            case 0xf6: length = 1; break;
            default: return 0;
            }
        } else if (value < 0x80) {
            uint8_t status = m->direct_running[track];
            if (!status) return 0;
            length = channel_length(status);
            m->direct[count++] = status;
        } else {
            if (value >= 0xf0) return 0;
            length = channel_length(value);
        }
    } else if (value >= 0x80 && (length || value != 0xf7)) {
        return 0;
    }
    if (!length && count == MPU401_DIRECT_CAP-1 && value != 0xf7) {
        /* Refuse the entire oversized SysEx, never send a prefix. */
        m->direct_command = 0;
        m->direct_count = 0;
        return 0;
    }
    m->direct[count++] = value;
    done = length ? count == length : value == 0xf7;
    if (done) {
        /* A refused byte may be retried; no complete packet is lost. */
        if (!m->sink || !m->sink(m->context,m->direct,count)) return 0;
        if (!system) m->direct_running[track] = m->direct[0];
        m->direct_command = 0;
        m->direct_count = m->direct_length = 0;
    } else {
        m->direct_count = (uint16_t)count;
        m->direct_length = (uint16_t)length;
    }
    return 1;
}

int mpu401_data(struct mpu401 *m, uint8_t value)
{
    struct mpu401_track *t;
    if (m->uart) return m->sink && m->sink(m->context,&value,1);
    if (m->argument) {
        uint8_t command = m->argument;
        m->argument = 0;
        if (command == 0xe0) {
            if (!value) return 0;
            m->tempo = value;
        } else m->selected = value;
        return 1;
    }
    if (m->direct_command) return direct_data(m,value);
    if (m->receive == NO_TRACK) return 0;
    t = &m->track[m->receive];
    if (!m->used) {
        if (value >= 0xf0) return 0;
        t->delay = value;
        m->used = 1;
        return 1;
    }
    if (m->used == 1) {
        if (value == END_TRACK) {
            t->midi[0] = value;
            m->length = 1;
            ++m->used;
        } else {
            uint8_t status = value & 0x80 ? value : t->running;
            if (status < 0x80 || status >= 0xf0) return 0;
            t->running = t->midi[0] = status;
            m->length = channel_length(status);
            ++m->used;
            if (value < 0x80) t->midi[m->used++ - 1u] = value;
        }
    } else {
        if (value >= 0x80) return 0;
        t->midi[m->used++ - 1u] = value;
    }
    if (m->used == m->length + 1u) {
        t->count = m->length;
        m->receive = NO_TRACK;
        m->used = 0;
        /* Emit due-now events without advancing other tracks' counters. */
        if (!t->delay && t->midi[0] != END_TRACK && m->sink &&
            m->sink(m->context,t->midi,t->count))
            t->count = 0;
        track_request(m);
    }
    return 1;
}
