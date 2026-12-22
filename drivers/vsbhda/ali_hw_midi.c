/* SPDX-License-Identifier: GPL-2.0-only
 * Built-in bank backend. Included by ferric_native.c after card definitions.
 * Device callbacks run at the head of a confirmed Voice-0 IRQ, before VSBHDA
 * enables nesting. No DOS, DPMI, allocation, or client IRQ dispatch here.
 */
#include "ali_midi_policy.h"
#include "ali_midi_bank.h"
#include "ali_midi_stream.h"
#include "ali_sf_bank.h"

#define NATIVE_MIDI_MASK 0x78f77ffeUL /* only ordinary PCM voices, never 0 */
#define NATIVE_MIDI_GRANT 0x4d32U
extern void VMPU_DrainHardware(void (*sink)(void *, unsigned), void *);
extern void VMPU_DiscardHardware(void);

struct native_bank_ref {
    uint32_t physical;
    const uint8_t *data;
};

struct native_hw_note {
    uint16_t wave;
    uint8_t key, vel;
};
static struct {
    struct audioout_info_s *owner;
    struct ali_midi midi;
    struct ali_midi_stream stream;
    struct native_hw_note pitch[32];
    uint32_t physical;
    const uint8_t *bank;
    uint32_t primary_bytes;
    struct native_bank_ref slots[2];
    volatile uint8_t request, status;
    uint8_t active, unlock, failed;
    uint8_t live, receiving;
    uint16_t handles[2];
    const uint8_t *windows[2];
    uint32_t upload_bytes, window_bytes;
} hw_midi;

static int native_midi_running(uint32_t *running)
{
    uint32_t r = inpd(NATIVE_BASE + START);
    uint32_t s = inpd(NATIVE_BASE + STOP);
    if ((inpd(NATIVE_BASE + CIR) & 31) != 0 ||
        inpd(NATIVE_BASE + AINTEN) != 1 || !(r & 1) || !(s & 1) ||
        (r & ~(NATIVE_MIDI_MASK | 1UL)) || (s & ~(NATIVE_MIDI_MASK | 1UL)) ||
        (s & ~r))
        return 0;
    *running = s;
    return 1;
}
static int native_midi_voice(unsigned v)
{
    return v > 0 && v < 32 && (NATIVE_MIDI_MASK & (1UL << v));
}
static int native_midi_stop(void *ctx, unsigned v)
{
    uint32_t running;
    (void)ctx;
    if (!native_midi_voice(v) || !native_midi_running(&running))
        return 0;
    if (running & (1UL << v))
        outpd(NATIVE_BASE + STOP, 1UL << v);
    return native_midi_running(&running) && !(running & (1UL << v));
}
static int native_midi_layers(void *ctx, unsigned bank, unsigned program,
                              unsigned key, unsigned vel, uint16_t *out)
{
    (void)ctx; (void)key; (void)vel;
    if (hw_midi.bank)
        return asb_layers(hw_midi.bank, bank == 0x4000U ? 128 : bank,
                          program, key, vel, out, ALI_MIDI_LAYERS);
    out[0] = (uint16_t)ali_builtin_wave(bank == 0x4000U, program);
    return 1;
}
static uint32_t native_midi_format(int looping, unsigned vel,
                                   const struct ali_midi_channel *c)
{
    unsigned effective = (vel * c->volume * c->expression) >> 14;
    unsigned att = effective ? 140 - effective : 255;
    unsigned p = c->pan < 64 ? 0x40 | ((64 - c->pan) >> 1) : (c->pan - 64) >> 1;
    return 0x80000000UL | ((uint32_t)p << 24) | ((uint32_t)att << 16) |
           (looping ? 0xb000UL : 0xa000UL);
}
static int native_midi_program(unsigned v, const struct native_hw_note *n,
                               const struct ali_midi_channel *c, int launch)
{
    uint32_t r, end_pitch, fmt, pa;
    int ok, looping;
    if (hw_midi.bank) {
        const uint8_t *region;
        int32_t d;
        if (n->wave >= asb_u32(hw_midi.bank + 8) || n->key > 127)
            return 0;
        region = asb_row(hw_midi.bank,n->wave);
        d = (int32_t)asb_u16(region + 16 + n->key * 2);
        d += ali_floor_div(d * ((int32_t)c->bend - 8192), 65536);
        d = ali_bank_clamp(d,1,65535);
        end_pitch = ((uint32_t)asb_u16(region + 12) << 16) | (uint32_t)d;
        looping = region[7];
        pa = hw_midi.physical + asb_u32(region + 8);
    } else {
        if (n->wave >= ALI_BUILTIN_WAVES)
            return 0;
        end_pitch = 0x00ff0000UL | ali_builtin_delta(n->key, c->bend, n->wave == 7);
        looping = n->wave != 7;
        pa = hw_midi.physical + n->wave * ALI_BUILTIN_STRIDE;
    }
    fmt = native_midi_format(looping, n->vel, c);
    if (!native_midi_voice(v) ||
        !native_midi_running(&r) || (launch && (r & (1UL << v))))
        return 0;
    /* A one-shot may already have ended before a controller update. */
    if (!launch && !(r & (1UL << v))) return 1;
    outp(NATIVE_BASE + CIR, v);
    if ((inpd(NATIVE_BASE + CIR) & 31) != v)
        return 0;
    if (launch) {
        outpd(NATIVE_BASE + CSO, 0);
        outpd(NATIVE_BASE + LBA, pa);
        outpd(NATIVE_BASE + EBUF1, 0x30000000UL);
        outpd(NATIVE_BASE + EBUF2, 0x30000000UL);
    }
    outpd(NATIVE_BASE + ESO_DELTA, end_pitch);
    outpd(NATIVE_BASE + FORMAT, fmt);
    ok = (!launch || inpd(NATIVE_BASE + LBA) == pa) &&
         inpd(NATIVE_BASE + ESO_DELTA) == end_pitch;
    outp(NATIVE_BASE + CIR, 0);
    if (!ok || !native_midi_running(&r))
        return 0;
    if (launch) {
        outpd(NATIVE_BASE + START, 1UL << v);
        if (!native_midi_running(&r) || (looping && !(r & (1UL << v))))
            return 0;
    }
    return 1;
}
static int native_midi_start(void *ctx, unsigned v, uint16_t w, unsigned key,
                             unsigned vel, const struct ali_midi_channel *c)
{
    struct native_hw_note n;
    (void)ctx;
    if (!native_midi_voice(v)) return 0;
    n.wave = w; n.key = (uint8_t)key; n.vel = (uint8_t)vel;
    if (!native_midi_program(v, &n, c, 1)) return 0;
    hw_midi.pitch[v] = n;
    return 1;
}
static int native_midi_controls(void *ctx, unsigned v, const struct ali_midi_channel *c)
{
    (void)ctx;
    return native_midi_voice(v) && native_midi_program(v, &hw_midi.pitch[v], c, 0);
}
static const struct ali_midi_ops native_midi_ops = {
    native_midi_layers, native_midi_start, native_midi_stop,
    native_midi_stop, native_midi_controls
};
static void native_midi_dispatch(void *ctx, unsigned op, unsigned a, unsigned b)
{
    unsigned i;
    (void)ctx;
    if (op == 0xff) {
        for (i=0; i<16 && !hw_midi.midi.held; ++i)
            (void)ali_midi_event(&hw_midi.midi, &native_midi_ops, 0, 0xb0+i, 120, 0);
        if (!hw_midi.midi.held) ali_midi_init(&hw_midi.midi, NATIVE_MIDI_MASK);
    } else {
        (void)ali_midi_event(&hw_midi.midi, &native_midi_ops, 0, op, a, b);
    }
}
static void native_midi_byte(void *unused, unsigned b)
{
    (void)unused;
    if (!hw_midi.midi.held)
        ali_midi_feed(&hw_midi.stream, (uint8_t)b, native_midi_dispatch, 0);
}
int ferric_native_sf_setup(void *h, uint32_t physical, const void *bank, unsigned bytes)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    uint32_t r;
    uint16_t result = 0;
    if (!ferric_native_selected(h) || hw_midi.owner ||
        physical < 0x100000UL || (physical & 1023U) ||
        !bytes || bytes > ASB_MAX_BYTES ||
        physical > ALI_DMA_LAST - (bytes - 1U) ||
        (!bank ? bytes != ALI_BUILTIN_BYTES :
                  !asb_validate((const uint8_t *)bank, bytes)))
        return 0;
    c = aui->card_private_data;
    if (c->rate != 48000 || !c->adapter.started || !native_irq_masked(c) ||
        !native_midi_running(&r) || r != 1 ||
        !(physical + bytes <= c->physical ||
          c->physical + NATIVE_BYTES <= physical) ||
        native_request(c, 8, c->token, &result) || result != NATIVE_MIDI_GRANT)
        return 0;
    ali_midi_init(&hw_midi.midi, NATIVE_MIDI_MASK);
    hw_midi.physical = physical;
    hw_midi.bank = bank;
    hw_midi.primary_bytes = bytes;
    hw_midi.slots[0].physical = physical;
    hw_midi.slots[0].data = bank;
    hw_midi.owner = aui;
    return 1;
}
int ferric_native_midi_setup(void *h, uint32_t physical)
{
    return ferric_native_sf_setup(h, physical, 0, ALI_BUILTIN_BYTES);
}
/* Both banks are retained for the entire boot. Only register slot 2
 * before unmasking IRQ11, using a separately verified XMS receipt. */
int ferric_native_sf_second(void *h, uint32_t physical, const void *bank, unsigned bytes)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    uint32_t running;
    if (!h || h != hw_midi.owner || hw_midi.status || !bank || !bytes ||
        bytes > ASB_DEFAULT_BYTES || physical < 0x100000UL || (physical & 1023U) ||
        physical > ALI_DMA_LAST - (bytes - 1U))
        return 0;
    c = aui->card_private_data;
    if (!native_irq_masked(c) || !native_midi_running(&running) || running != 1 ||
        !(physical + bytes <= c->physical || c->physical + NATIVE_BYTES <= physical) ||
        !(physical + bytes <= hw_midi.physical ||
          hw_midi.physical + hw_midi.primary_bytes <= physical) ||
        !asb_validate(bank, bytes))
        return 0;
    hw_midi.slots[1].physical = physical;
    hw_midi.slots[1].data = bank;
    hw_midi.active = hw_midi.status = 1;
    return 1;
}

/* Resident owns both full windows throughout the boot. Foreground can
 * write an inactive window via XMS Move; it never lends us its own memory. */
int ferric_native_sf_live(void *h, uint32_t second,
                          const void *first_map, unsigned first_handle,
                          const void *second_map, unsigned second_handle, uint32_t window_bytes)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    uint32_t running, first = hw_midi.physical;
    if ((window_bytes != ASB_DEFAULT_BYTES && window_bytes != ASB_MAX_BYTES) ||
        hw_midi.primary_bytes > window_bytes ||
        !h || h != hw_midi.owner || hw_midi.status || !first_map || !second_map ||
        !first_handle || !second_handle || first_handle == second_handle ||
        (first & 4095U) || (hw_midi.bank && first_map != hw_midi.bank) ||
        first > ALI_DMA_LAST - (window_bytes - 1U) ||
        second < 0x100000UL || (second & 4095U) ||
        second > ALI_DMA_LAST - (window_bytes - 1U) ||
        !(first + window_bytes <= second || second + window_bytes <= first))
        return 0;
    c = aui->card_private_data;
    if (!native_irq_masked(c) || !native_midi_running(&running) || running != 1 ||
        !(first + window_bytes <= c->physical || c->physical + NATIVE_BYTES <= first) ||
        !(second + window_bytes <= c->physical || c->physical + NATIVE_BYTES <= second))
        return 0;
    hw_midi.slots[1].physical = second;
    hw_midi.windows[0] = first_map;
    hw_midi.windows[1] = second_map;
    hw_midi.handles[0] = (uint16_t)first_handle;
    hw_midi.handles[1] = (uint16_t)second_handle;
    hw_midi.window_bytes = window_bytes;
    hw_midi.live = 1;
    hw_midi.active = hw_midi.status = 1;
    return 1;
}

static void native_midi_upload(unsigned opcode)
{
    unsigned other = 2U - hw_midi.active;
    if (!hw_midi.live || hw_midi.failed || hw_midi.request) return;
    if (opcode == 1 && !hw_midi.receiving) {
        hw_midi.upload_bytes = 0;
        hw_midi.receiving = (uint8_t)(other + 1);
    } else if (opcode == 2 && hw_midi.receiving == other + 1) {
        const uint8_t *data = hw_midi.windows[other];
        /* Explicit size handshake: never accept an old or partial length. */
        if (hw_midi.upload_bytes <= hw_midi.window_bytes && asb_validate(data,hw_midi.upload_bytes)) {
            hw_midi.slots[other].data = data;
            hw_midi.receiving = 0;
            hw_midi.status = 0x80;
            hw_midi.request = (uint8_t)(other + 1);
        } else {
            hw_midi.receiving = 0; /* old active bank was not changed */
        }
    } else if (opcode == 3) hw_midi.receiving = 0;
}

/* Extension to the emulated SB mixer, never the physical mixer. */
int ferric_native_bank_read(void *h, unsigned index)
{
    if (!h || h != hw_midi.owner || !hw_midi.status)
        return -1;
    switch (index) {
    case 0xc8: return 'F';
    case 0xc9: return 'B';
    case 0xca: return 1;
    case 0xcb: return hw_midi.status;
    case 0xd0: return hw_midi.live ? 'L' : -1;
    case 0xda: return hw_midi.live ? (int)(hw_midi.window_bytes >> 20) : -1;
    case 0xd1: return hw_midi.live ? hw_midi.receiving : -1;
    case 0xd2: return !hw_midi.live ? -1 :
        hw_midi.receiving ? (int)(hw_midi.handles[hw_midi.receiving-1] & 255U) : 0;
    case 0xd3: return !hw_midi.live ? -1 :
        hw_midi.receiving ? (int)(hw_midi.handles[hw_midi.receiving-1] >> 8) : 0;
    }
    return -1;
}
int ferric_native_bank_write(void *h, unsigned index, unsigned value)
{
    unsigned previous;
    if (!h || h != hw_midi.owner || !hw_midi.status)
        return 0;
    if (hw_midi.live && index >= 0xd6 && index <= 0xd9) {
        unsigned shift = (index - 0xd6) * 8;
        if (hw_midi.receiving) {
            hw_midi.upload_bytes &= ~(255UL << shift);
            hw_midi.upload_bytes |= (uint32_t)(value & 255U) << shift;
        }
        return 1;
    }
    previous = hw_midi.unlock;
    hw_midi.unlock = 0;
    if (index == 0xcc && value == 0x46) hw_midi.unlock = 1;
    else if (index == 0xcd && value == 0x42 && previous == 1) hw_midi.unlock = 2;
    else if (index == 0xd5 && previous == 2 && hw_midi.live)
        native_midi_upload(value);
    else if (index == 0xce && previous == 2 && !hw_midi.live && value >= 0x11 && value <= 0x12 &&
             !hw_midi.failed && !hw_midi.request &&
             hw_midi.status != 0x80 && hw_midi.active != value - 0x10) {
        hw_midi.status = 0x80;
        hw_midi.request = (uint8_t)(value - 0x10); /* publish last */
    }
    return (index >= 0xcc && index <= 0xce) || (hw_midi.live && index == 0xd5);
}

/* One transaction inside the already-owned non-nested Voice-0 IRQ.
 * No pointer change is allowed until all admitted MIDI voices verify idle. */
static void native_midi_switch(unsigned choice, uint32_t running)
{
    const struct native_bank_ref *slot = &hw_midi.slots[choice - 1];
    if (running & NATIVE_MIDI_MASK)
        outpd(NATIVE_BASE + STOP, running & NATIVE_MIDI_MASK);
    if (!native_midi_running(&running) || running != 1) {
        hw_midi.failed = 1;
        hw_midi.status = 0xff;
        hw_midi.request = 0;
        VMPU_DiscardHardware();
        return;
    }
    VMPU_DiscardHardware();
    memset(&hw_midi.stream, 0, sizeof(hw_midi.stream));
    ali_midi_init(&hw_midi.midi, NATIVE_MIDI_MASK);
    hw_midi.bank = slot->data;
    hw_midi.physical = slot->physical;
    hw_midi.active = (uint8_t)choice;
    hw_midi.request = 0;
    hw_midi.status = (uint8_t)choice;
}

void ferric_native_midi_tick(void *h)
{
    unsigned v;
    uint32_t running;
    if (!h || hw_midi.owner != h) return;
    if (hw_midi.failed) {
        VMPU_DiscardHardware();
        return;
    }
    if (!native_midi_running(&running)) {
        hw_midi.failed = 1;
        if (hw_midi.status) hw_midi.status = 0xff;
        hw_midi.request = 0;
        VMPU_DiscardHardware();
        return;
    }
    if (hw_midi.request) {
        native_midi_switch(hw_midi.request, running);
        return;
    }
    for (v=1; v<32; ++v) {
        struct ali_midi_voice *x = &hw_midi.midi.voices[v-1];
        if ((running & (1UL << v)) || x->state == AM_FREE) continue;
        if (x->state == AM_RELEASE)
            (void)ali_midi_reap(&hw_midi.midi, v);
        else if (hw_midi.bank ? !asb_row(hw_midi.bank,hw_midi.pitch[v].wave)[7] :
                               hw_midi.pitch[v].wave == 7)
            x->state = AM_FREE; /* End of a completed one-shot. */
    }
    VMPU_DrainHardware(native_midi_byte, 0);
    if (hw_midi.midi.held) {
        hw_midi.failed = 1;
        if (hw_midi.status) hw_midi.status = 0xff;
        if (native_midi_running(&running) && (running & NATIVE_MIDI_MASK))
            outpd(NATIVE_BASE + STOP, running & NATIVE_MIDI_MASK);
        VMPU_DiscardHardware();
        /* Fault response never releases the sample block or affects voice 0. */
    }
}
