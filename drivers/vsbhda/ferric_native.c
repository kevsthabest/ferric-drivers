/* SPDX-License-Identifier: GPL-2.0-only
 * Included in the pinned review build's AU_CARDS.C. Never autodetected. */
#include <conio.h>
#include <stdio.h>
#include <string.h>
#include "DPMI.H"
#include "LINEAR.H"
#include "ali_voice0.c"
#include "ali_voice0_pm.c"
#include "ali_synth_probe.h"

#define NATIVE_BASE 0xed00U
#define NATIVE_BYTES 4096U
#define NATIVE_GLOBAL 0xd4U
#define NATIVE_VOLUME 0xa8U
#define OPTION1_GLOBAL 0x80000001UL
#define BOOT_VOLUME 0x00008080UL
extern unsigned int _linear_rmstack;
extern int ferric_native_requested;
extern int ferric_native_trace_requested;

struct native_card {
    uint16_t segment, entry, token;
    struct ali_grant grant;
    struct ali_lease lease;
    struct ali_voice_adapter adapter;
    struct ali_voice_pm pm;
    uint32_t physical;
    unsigned rate;
    int mapped;
    volatile uint32_t trace_irqs, trace_blocks, trace_nonzero;
    volatile uint32_t trace_refill_invalid, trace_refill_equal, trace_refill_room;
    uint8_t trace_snapshot[32];
};

static int native_request(struct native_card *c, uint16_t op, uint16_t token,
                          uint16_t *reply)
{
    __dpmi_regs r = {0};
    r.x.cs = c->segment;
    r.x.ip = c->entry;
    r.x.ax = 8;
    r.x.cx = 0x5052;
    r.x.si = op;
    r.x.di = token;
    if (__dpmi_simulate_real_mode_procedure_retf(&r) ||
        (r.x.flags & 1) || r.x.cx != 0x5052 || r.x.dx != 0x414c)
        return -1;
    if (r.x.ax)
        return r.x.bx == 0 ? r.x.ax : -1;
    *reply = r.x.bx;
    return 0;
}

static int native_token_op(struct native_card *c, unsigned op)
{
    uint16_t reply = 0;
    return c->token && native_request(c, op, c->token, &reply) == 0 &&
        c->token == reply;
}

/* No DOS transfer-buffer use after returning from detect. */
static int native_detect(struct audioout_info_s *aui)
{
    struct native_card *c = aui->card_private_data;
    __dpmi_regs r = {0}, v = {0};
    uint16_t reply = 0;
    volatile unsigned char *scratch;
    unsigned char saved[3];
    int error;
    if (!_linear_rmstack || _linear_rmstack < 0x500UL || _linear_rmstack > 0x9fffdUL)
        return 0;
    scratch = NearPtr(_linear_rmstack);
    saved[0] = scratch[0]; saved[1] = scratch[1]; saved[2] = scratch[2];
    scratch[0] = 0xcd; scratch[1] = 0x2f; scratch[2] = 0xcb;
    r.x.cs = _linear_rmstack >> 4;
    r.x.ip = _linear_rmstack & 15;
    r.x.ax = 0x1684;
    r.x.bx = 0xfd0d;
    error = __dpmi_simulate_real_mode_procedure_retf(&r);
    scratch[0] = saved[0]; scratch[1] = saved[1]; scratch[2] = saved[2];
    if (error || !(r.x.es | r.x.di))
        return 0;
    c->segment = v.x.cs = r.x.es;
    c->entry = v.x.ip = r.x.di;
    if (__dpmi_simulate_real_mode_procedure_retf(&v) || (v.x.flags & 1) ||
        v.x.ax != 0x0101 || v.x.bx != 0xfd0d || v.x.cx != 0x484c || v.x.dx != 0x414c ||
        native_request(c, 0, 0, &reply) || reply != 4)
        return 0;
    if (native_request(c, 5, 0, &reply) || reply != 1) {
        printf("ALINATIVE: pre-routed ALi audio unavailable\n");
        return 0;
    }
    aui->card_irq = 11;
    aui->card_buffers = 2;
    return 1;
}

static void native_rate(struct audioout_info_s *aui)
{
    struct native_card *c = aui->card_private_data;
    if (!c->mapped || !aui->card_pDmaBuffer) {
        aui->freq_card = 0;
        return;
    }
    c->rate = aui->freq_card;
    aui->card_dmasize = NATIVE_BYTES;
}

static unsigned native_position(struct audioout_info_s *aui)
{
    struct native_card *c = aui->card_private_data;
    unsigned samples;
    if (!c->adapter.started || (inpd(NATIVE_BASE + 0xa0) & 0x1f) != 0 ||
        (samples = inpw(NATIVE_BASE + 0xe2)) >= NATIVE_BYTES / 4)
        return (aui->card_dmalastput + aui->card_bytespersign) % NATIVE_BYTES;
    return samples * 4;
}

/* A modulo cursor cannot establish how many laps elapsed. Recheck only
 * the current write window, and refuse ambiguous equality or invalid CSO.
 * Return only whole stereo frames that fit with the same safety gap.
 * Zero means no valid write window; the caller must not advance on zero. */
static unsigned native_refill_limit(struct audioout_info_s *aui, unsigned samples)
{
    struct native_card *c = aui->card_private_data;
    unsigned cursor, put = aui->card_dmalastput, room, limit;
    if (!c->adapter.started || aui->card_dmasize != NATIVE_BYTES ||
        aui->sampleshift_card != 1 || !samples || samples > NATIVE_BYTES / 2 ||
        (samples & 1) || put >= NATIVE_BYTES || (put & 3) ||
        (inpd(NATIVE_BASE + 0xa0) & 0x1f) != 0)
        goto invalid;
    cursor = inpw(NATIVE_BASE + 0xe2);
    if (cursor >= NATIVE_BYTES / 4 ||
        (inpd(NATIVE_BASE + 0xa0) & 0x1f) != 0)
        goto invalid;
    cursor *= 4;
    if (cursor == put) {
        if (ferric_native_trace_requested)
            c->trace_refill_equal++;
        return 0;
    }
    room = cursor > put ? cursor - put : NATIVE_BYTES - put + cursor;
    limit = room > aui->card_buffer_protection ?
        ((room - aui->card_buffer_protection) / 4U) * 2U : 0;
    if (samples > limit) {
        if (ferric_native_trace_requested)
            c->trace_refill_room++;
        return limit;
    }
    return samples;

invalid:
    if (ferric_native_trace_requested)
        c->trace_refill_invalid++;
    return 0;
}

/* Instantaneous exact-room witness for a future transactional writer.
 * Never derive elapsed frames or hold a reservation from this modulo CSO.
 * Unlike native_position, this path never substitutes the producer.
 * It observes the currently selected voice without changing its selector.
 */
static int native_exact_window(struct audioout_info_s *aui, unsigned frames,
                               unsigned *cursor_bytes)
{
    struct native_card *c = aui->card_private_data;
    unsigned cursor, put = aui->card_dmalastput, room;
    uint32_t running;
    if (!cursor_bytes || !c || !c->mapped || !c->adapter.started ||
        !aui->card_pDmaBuffer || aui->card_dmasize != NATIVE_BYTES ||
        aui->sampleshift_card != 1 || !frames || frames >= NATIVE_BYTES / 4 ||
        put >= NATIVE_BYTES || (put & 3) ||
        (inpd(NATIVE_BASE + CIR) & 0x1f) != 0)
        return 0;
    running = inpd(NATIVE_BASE + START);
    if (running == UINT32_MAX || !(running & 1))
        return 0;
    cursor = inpw(NATIVE_BASE + 0xe2);
    if (cursor >= NATIVE_BYTES / 4 ||
        (inpd(NATIVE_BASE + CIR) & 0x1f) != 0)
        return 0;
    cursor *= 4;
    if (cursor == put) return 0;
    room = cursor > put ? cursor - put : NATIVE_BYTES - put + cursor;
    if (room < frames * 4U || room - frames * 4U < aui->card_buffer_protection)
        return 0;
    *cursor_bytes = cursor;
    return 1;
}

static int native_interrupt(void *opaque)
{
    struct native_card *c = opaque;
    int handled = ali_voice0_irq(&c->adapter);
    if (handled && ferric_native_trace_requested)
        c->trace_irqs++;
    return handled;
}

static const struct sndcard_info_s native_card_info = {
    "Ferric ALi M5451", 0, native_detect, NULL, NULL, NULL, native_rate,
    NULL, native_position, native_interrupt, NULL, NULL, NULL,
    sizeof(struct native_card)
};

int ferric_native_selected(void *h)
{
    struct audioout_info_s *aui = h;
    return aui && aui->card_handler == &native_card_info;
}

/* Observe the actual PCM handoff, without writing a second time or
 * printing from the hardware ISR. The mixer writes at most one ring. */
static void ferric_native_trace_pcm(void *h, const char *pcm, unsigned bytes)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    unsigned i;
    if (!ferric_native_trace_requested || !ferric_native_selected(h) || !bytes)
        return;
    c = aui->card_private_data;
    if (!c->adapter.started)
        return;
    c->trace_blocks++;
    for (i = 0; i < bytes && i < NATIVE_BYTES; ++i)
        if (pcm[i]) {
            c->trace_nonzero++;
            break;
        }
}

/* Counted native submission primitive for an explicit future sole
 * producer. The caller must own this ring/epoch for the entire call and
 * supply a nonoverlapping private PCM buffer. Keep the existing refill
 * protection and legacy AU_writedata route untouched. A receipt counts
 * software copies, never elapsed samples, DAC output or PCI retirement. */
unsigned ferric_native_copy_prefix(void *h, const short *pcm, unsigned frames)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    uint32_t running;
    unsigned accepted, bytes, put, first;
    const char *source = (const char *)pcm;
    if (!ferric_native_selected(h) || !pcm || !frames ||
        frames > NATIVE_BYTES / 4)
        return 0;
    c = aui->card_private_data;
    if (!c || !c->mapped || !c->adapter.started || c->adapter.stop_attempted ||
        c->lease.phase != ALI_ARMED || !aui->card_pDmaBuffer)
        return 0;
    running = inpd(NATIVE_BASE + START);
    if (running == UINT32_MAX || !(running & 1U)) return 0;
    accepted = native_refill_limit(aui, frames * 2U) / 2U;
    if (!accepted) return 0;

    /* The guard validated the 4 KiB geometry, whole-frame producer
     * offset and real selected Voice 0 CSO. Finish both segments before
     * committing the producer or returning the copied-prefix receipt. */
    bytes = accepted * 4U;
    put = aui->card_dmalastput;
    first = NATIVE_BYTES - put;
    if (first > bytes) first = bytes;
    memcpy(aui->card_pDmaBuffer + put, source, first);
    if (first < bytes) memcpy(aui->card_pDmaBuffer, source + first, bytes - first);
    aui->card_dmalastput = (put + bytes) % NATIVE_BYTES;
    ferric_native_trace_pcm(h, source, bytes);
    return accepted;
}

static void trace_dword(uint8_t *dst, uint32_t val)
{
    unsigned i;
    for (i = 0; i < 4; ++i)
        dst[i] = (uint8_t)(val >> (8 * i));
}

/* Optional read-only diagnostics over otherwise unused emulated mixer
 * indices. A read of E0 latches the report; subsequent bytes never touch
 * the hardware, the selected voice, interrupt status or DMA contents. */
int ferric_native_trace_read(void *h, unsigned index)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    uint16_t cso;
    uint8_t *d;
    if (!ferric_native_trace_requested || !ferric_native_selected(h) ||
        index < 0xe0 || index > 0xff)
        return -1;
    c = aui->card_private_data;
    if (!c->adapter.started)
        return -1;
    d = c->trace_snapshot;
    if (index == 0xe0) {
        cso = 0xffff;
        if ((inpd(NATIVE_BASE + CIR) & 0x1f) == 0)
            cso = inpw(NATIVE_BASE + 0xe2);
        d[0] = 'F'; d[1] = 'A'; d[2] = 1;
        d[3] = cso < NATIVE_BYTES / 4;
        d[4] = (uint8_t)cso; d[5] = (uint8_t)(cso >> 8);
        trace_dword(d + 6, c->trace_irqs);
        trace_dword(d + 10, c->trace_blocks);
        trace_dword(d + 14, c->trace_nonzero);
        /* Keep the original 18-byte report ABI; append an optional trailer. */
        d[18] = 'R'; d[19] = 'F';
        trace_dword(d + 20, c->trace_refill_invalid);
        trace_dword(d + 24, c->trace_refill_equal);
        trace_dword(d + 28, c->trace_refill_room);
    }
    return d[index - 0xe0];
}

int ferric_native_buffer(void *h, uint32_t physical, void *mapped,
                         unsigned bytes, unsigned period)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    if (!ferric_native_selected(h) || !mapped || bytes != NATIVE_BYTES ||
        period != NATIVE_BYTES / 2 || (physical & 1023U) ||
        physical < 0x100000UL || physical > 0x3fffffffUL - (NATIVE_BYTES - 1))
        return 0;
    c = aui->card_private_data;
    if (!c || c->mapped)
        return 0;
    c->physical = physical;
    c->mapped = 1;
    aui->card_period_size = period;
    aui->card_pDmaBuffer = mapped;
    return 1;
}

static int native_current(void *p, const struct ali_lease *l)
{
    struct native_card *c = p;
    return l == &c->lease && native_token_op(c, 2);
}

static int native_pinned_command(void *p, uint16_t *value)
{
    if (!native_token_op(p, 2))
        return 0;
    *value = 7; /* the provider verified the full PCI command in this call */
    return 1;
}

static int native_irq_masked(void *p)
{
    (void)p;
    return (inp(0xa1) & 8U) != 0;
}

/* This path never writes PCI command or the PIC. The backend retains
 * resources for the boot, so these legacy hooks must never authorize I/O. */
static int native_refuse_mask(void *p) { (void)p; return 0; }
static int native_refuse_command(void *p, uint16_t w) { (void)p; (void)w; return 0; }

/* AC97 rev 01, initialized by firmware. Do not reset the shared bridge
 * or codec on a cold/busy response. All calls happen before IRQ delivery. */
static int native_codec_wait(unsigned reg, uint32_t *value)
{
    unsigned i;
    uint32_t start = inpd(NATIVE_BASE + 0xc8);
    if (start == UINT32_MAX)
        return 0;
    for (i = 0; i < 8192; ++i) {
        uint32_t sample = inpd(NATIVE_BASE + 0xc8);
        uint32_t data = inpd(NATIVE_BASE + reg);
        if (sample == UINT32_MAX || data == UINT32_MAX)
            return 0;
        if (!(data & 0x8000U) && sample != start) {
            *value = data;
            return 1;
        }
    }
    return 0;
}

static int native_codec(struct native_card *c, unsigned port, uint16_t reg,
                        uint16_t value, uint16_t *readback)
{
    uint32_t r;
    if (!native_token_op(c, 2) || !native_codec_wait(port, &r))
        return 0;
    outpd(NATIVE_BASE + port, ((uint32_t)value << 16) | 0x8000U | reg);
    if (!native_codec_wait(port, &r))
        return 0;
    if (readback)
        *readback = (uint16_t)(r >> 16);
    return 1;
}

static int native_codec_start(struct native_card *c)
{
    static const uint16_t mixer[][2] = {
        {0x02, 0x0606}, {0x04, 0x0606}, {0x06, 0x0006}, {0x18, 0x0808}
    };
    uint16_t power, id1, id2, readback;
    unsigned i;
    if (!native_codec(c, 0x44, 0x26, 0, &power) || power == 0xffff || (power & 0x0f) != 0x0f ||
        !native_codec(c, 0x44, 0x7c, 0, &id1) || id1 == 0 || id1 == 0xffff ||
        !native_codec(c, 0x44, 0x7e, 0, &id2) || id2 == 0 || id2 == 0xffff ||
        !native_codec(c, 0x40, 0x26, 0, NULL))
        return 0;
    for (i = 0; i < sizeof mixer / sizeof mixer[0]; ++i) {
        unsigned reg = mixer[i][0];
        if (!native_codec(c, 0x40, reg, mixer[i][1], NULL))
            return 0;
        /* Attenuation and mute are required on master and PCM. The
         * headphone/mono endpoints can be unimplemented by the codec. */
        if ((reg == 0x02 || reg == 0x18) &&
            (!native_codec(c, 0x44, reg, 0, &readback) ||
             (readback & 0x9f1fU) != mixer[i][1]))
            return 0;
    }
    return native_codec(c, 0x44, 0x26, 0, &power) && power != 0xffff && (power & 0x0f) == 0x0f;
}

/* Record only the reads the idle gate already makes. In particular, do
 * not resample registers after a failed token or a short-circuited read. */
struct native_idle_trace {
    struct ali_voice_pm *pm;
    uint32_t value, first_timer;
    uint16_t port;
    unsigned timer_reads;
    int ok, saw_target;
};

static int native_idle_read(void *opaque, uint16_t port, uint32_t *value)
{
    struct native_idle_trace *trace = opaque;
    trace->port = port;
    trace->ok = ali_voice_pm_ops.read32(trace->pm, port, value);
    if (trace->ok == 1) {
        trace->value = *value;
        if (port == NATIVE_BASE + MISCINT && *value == TIMER_TARGET)
            trace->saw_target = 1;
        if (port == NATIVE_BASE + 0xc8U && trace->timer_reads++ == 0)
            trace->first_timer = *value;
    }
    return trace->ok;
}

/* Use the two controller defaults already applied by gate1_audio_init
 * (not the much broader bridge reset or PCI/IRQ config). Accept only
 * the observed DynaBook idle inputs and the Option 1 values. The
 * boot-lifetime claim is in place before either write; this does not
 * arm any voice or change interrupt routing. */
struct native_defaults { uint32_t global, volume; };

static int native_read_defaults(struct native_defaults *d)
{
    d->global = inpd(NATIVE_BASE + NATIVE_GLOBAL);
    d->volume = inpd(NATIVE_BASE + NATIVE_VOLUME);
    return (d->global == 0 || d->global == OPTION1_GLOBAL) &&
           (d->volume == 0 || d->volume == BOOT_VOLUME);
}

static int native_apply_defaults(struct native_card *c, const struct native_defaults *before)
{
    struct native_defaults now;
    if (!native_token_op(c, 2) || !native_irq_masked(c) ||
        !ali_voice0_preroute_idle(ali_voice_pm_ops.read32, &c->pm) ||
        !native_read_defaults(&now) || now.global != before->global ||
        now.volume != before->volume)
        return 0;
    if (now.global != OPTION1_GLOBAL) {
        outpd(NATIVE_BASE + NATIVE_GLOBAL, OPTION1_GLOBAL);
        if (inpd(NATIVE_BASE + NATIVE_GLOBAL) != OPTION1_GLOBAL)
            return 0;
    }
    if (now.volume != 0)
        outpd(NATIVE_BASE + NATIVE_VOLUME, 0);
    return inpd(NATIVE_BASE + NATIVE_GLOBAL) == OPTION1_GLOBAL &&
           inpd(NATIVE_BASE + NATIVE_VOLUME) == 0;
}

/* An actual reset may set the same timer-only flag as firmware.
 * Never acknowledge a mixed status or a live engine. */
static int native_ack_timer(struct native_card *c)
{
    uint32_t misc;
    if (!native_token_op(c, 2) || !native_irq_masked(c) ||
        !address_engines_quiet(ali_voice_pm_ops.read32, &c->pm, 1) ||
        ali_voice_pm_ops.read32(&c->pm, NATIVE_BASE + MISCINT, &misc) != 1 ||
        (misc != 0 && misc != TIMER_TARGET))
        return 0;
    if (misc == TIMER_TARGET)
        outpd(NATIVE_BASE + MISCINT, TIMER_TARGET);
    return ali_voice0_preroute_idle(ali_voice_pm_ops.read32, &c->pm);
}

/* Called only by the guarded MAIN after its actual ISR + traps are
 * installed. Refusals after promotion retain the card, ring and vectors. */
int ferric_native_arm(void *h)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    struct ali_ring ring = {0};
    struct native_idle_trace trace = {0};
    struct native_defaults defaults, now;
    int status;
    if (!ferric_native_selected(h))
        return FERRIC_CLEAN_REFUSAL;
    c = aui->card_private_data;
    if (!c->mapped || c->token || c->rate < 4000 || c->rate > 48000) {
        printf("ALINATIVE: fail=arm-input mapped=%d rate=%u token-present=%u\n",
               c->mapped, c->rate, (unsigned)(c->token != 0));
        return FERRIC_CLEAN_REFUSAL;
    }
    status = native_request(c, 1, 0, &c->token);
    if (status) {
        printf("ALINATIVE: fail=reserve status=%d\n", status);
        return status < 0 || status == 7 ? FERRIC_RETAIN : FERRIC_CLEAN_REFUSAL;
    }
    if (!c->token)
        return FERRIC_RETAIN;
    c->grant.ticket = c->token;
    c->grant.id = 0x545110b9UL;
    c->grant.port = NATIVE_BASE;
    c->grant.bdf = 6U << 3;
    c->grant.revision = 1;
    c->grant.irq = 11;
    c->grant.kind = ALI_PLAYBACK;
    ring.start = c->physical;
    ring.bytes = NATIVE_BYTES;
    ring.period = NATIVE_BYTES / 2;
    ring.last_routed_byte = 0x3fffffffUL;
    ring.pinned = 1;
    ring.irq_handler_ready = 1;
    if (!ali_bind(&c->lease, &c->grant, &ring)) {
        printf("ALINATIVE: fail=bind\n");
        goto decline;
    }
    c->pm.owner = c;
    c->pm.lease = &c->lease;
    c->pm.prove_current = native_current;
    c->pm.irq11_masked = native_irq_masked;
    c->pm.mask_irq11 = native_refuse_mask;
    c->pm.read_pci_command = native_pinned_command;
    c->pm.write_pci_command = native_refuse_command;
    c->adapter.io = &ali_voice_pm_ops;
    c->adapter.context = &c->pm;
    c->adapter.lease = &c->lease;
    c->adapter.fresh = &c->grant;
    c->adapter.rate = c->rate;
    if (!native_token_op(c, 2)) {
        printf("ALINATIVE: fail=route-recheck\n");
        goto decline;
    }
    trace.pm = &c->pm;
    if (!observe_idle(native_idle_read, &trace, 1)) {
        if (trace.ok == 1)
            printf("ALINATIVE: fail=idle port=%04x value=%04x%04x timer-first=%04x%04x samples=%u\n",
                   (unsigned)trace.port, (unsigned)(trace.value >> 16),
                   (unsigned)(trace.value & 0xffffU), (unsigned)(trace.first_timer >> 16),
                   (unsigned)(trace.first_timer & 0xffffU), trace.timer_reads);
        else
            printf("ALINATIVE: fail=idle-read port=%04x rc=%d\n",
                   (unsigned)trace.port, trace.ok);
        goto decline;
    }
    if (!native_read_defaults(&defaults)) {
        printf("ALINATIVE: fail=controller-baseline\n");
        goto decline;
    }
    if (!native_token_op(c, 4))
        return FERRIC_RETAIN;
    if (trace.saw_target && !native_ack_timer(c)) {
        printf("ALINATIVE: fail=timer-ack\n");
        return FERRIC_RETAIN;
    }
    if (!native_token_op(c, 2) || !native_irq_masked(c) ||
        !address_engines_quiet(ali_voice_pm_ops.read32, &c->pm, 0) ||
        !native_read_defaults(&now) || now.global != defaults.global ||
        now.volume != defaults.volume || !native_token_op(c, 6)) {
        printf("ALINATIVE: fail=local-audio-reset\n");
        return FERRIC_RETAIN;
    }
    if (!native_ack_timer(c) || !native_read_defaults(&defaults) ||
        !native_apply_defaults(c, &defaults)) {
        printf("ALINATIVE: fail=post-reset-defaults\n");
        return FERRIC_RETAIN;
    }
    if (!native_codec_start(c))
        return FERRIC_RETAIN;
    return ali_voice0_arm(&c->adapter) == FERRIC_STARTED ? FERRIC_STARTED : FERRIC_RETAIN;

decline:
    if (!native_token_op(c, 3))
        return FERRIC_RETAIN;
    c->token = 0;
    return FERRIC_CLEAN_REFUSAL;
}

/* Startup-only opt-in probe. The matched loader still masks IRQ11 and
 * owns both locked buffers. No other live user of CIR is admitted here. */
struct native_note_ctx {
    struct native_card *card;
    uint32_t sample_pa;
    int granted;
};
static int native_note_admit(void *opaque, const struct ali_synth_sample *sample)
{
    struct native_note_ctx *n = opaque;
    struct native_card *c = n->card;
    return n->granted && sample->start == n->sample_pa &&
        sample->pcm_start == c->physical && sample->pcm_bytes == NATIVE_BYTES &&
        c->adapter.started && !c->adapter.stop_attempted &&
        c->lease.phase == ALI_ARMED && native_irq_masked(c) &&
        native_token_op(c, 2);
}
static int native_note_read(void *opaque, uint16_t reg, uint32_t *v)
{
    (void)opaque;
    switch (reg) {
    case 0x80: case 0x84: case 0x98: case 0xa0: case 0xa4: case 0xc8:
    case 0xe4: case 0xe8:
        *v = inpd(NATIVE_BASE + reg);
        return 1;
    default: return 0;
    }
}
static int native_note_write(void *opaque, uint16_t reg, uint32_t v)
{
    struct native_note_ctx *n = opaque;
    unsigned voice = inpd(NATIVE_BASE + CIR) & 31;
    if (!n->granted || !native_irq_masked(n->card))
        return 0;
    switch (reg) {
    case 0x80: case 0x84: if (v != 2 || voice != 0) return 0; break;
    case 0xe4: if (v != n->sample_pa || voice != 1) return 0; break;
    case 0xe0: case 0xe8: case 0xf0: case 0xf4: case 0xf8:
        if (voice != 1) return 0;
        break;
    default: return 0;
    }
    outpd(NATIVE_BASE + reg, v);
    return 1;
}
static int native_note_select(void *opaque, uint8_t v)
{
    struct native_note_ctx *n = opaque;
    if (!n->granted || v > 1 || !native_irq_masked(n->card) ||
        (inpd(NATIVE_BASE + CIR) & 31) > 1)
        return 0;
    outp(NATIVE_BASE + CIR, v);
    return (inpd(NATIVE_BASE + CIR) & 31) == v;
}
static const struct ali_synth_ops native_note_ops = {
    native_note_admit, native_note_read, native_note_write, native_note_select
};

static int native_note_moved(unsigned voice, unsigned frames)
{
    uint32_t t, now;
    unsigned first, i;
    int moved = 0;
    if ((inpd(NATIVE_BASE + CIR) & 31) != voice) return 0;
    t = inpd(NATIVE_BASE + STIMER);
    first = inpw(NATIVE_BASE + CSO + 2);
    if (t == UINT32_MAX || first >= frames) return 0;
    for (i = 0; i < 32768; ++i) {
        unsigned sample = inpw(NATIVE_BASE + CSO + 2);
        now = inpd(NATIVE_BASE + STIMER);
        if ((inpd(NATIVE_BASE + CIR) & 31) != voice || sample >= frames ||
            now == UINT32_MAX || now - t >= 0x80000000UL)
            return 0;
        if (sample != first) moved = 1;
        if (now - t >= 2048) return moved;
    }
    return 0;
}

/* 1 = both moved and voice 1 stopped; 0 = refusal or inconclusive, with
 * no unconfirmed active sample; -1 = retain, do not unmask or retry. */
int ferric_native_note_probe(void *h, uint32_t physical)
{
    struct audioout_info_s *aui = h;
    struct native_note_ctx ctx;
    struct ali_synth_probe p = {0};
    struct ali_synth_sample sample = {0};
    uint16_t mask = 0;
    int v0 = 0, v1 = 0, started, stopped;
    if (!ferric_native_selected(h)) return 0;
    ctx.card = aui->card_private_data;
    ctx.sample_pa = physical;
    ctx.granted = 0;
    sample.start = physical;
    sample.bytes = 512;
    sample.routed_last = ALI_DMA_LAST;
    sample.pcm_start = ctx.card->physical;
    sample.pcm_bytes = NATIVE_BYTES;
    if (ctx.card->rate != 48000 || !native_irq_masked(ctx.card) ||
        physical < 0x100000UL || (physical & 1023) ||
        !ali_synth_sample_ok(&sample) ||
        native_request(ctx.card, 7, ctx.card->token, &mask) != 0 || mask != 3)
        return 0;
    ctx.granted = 1;
    started = ali_synth_start(&p, &native_note_ops, &ctx, &sample);
    if (started) {
        v0 = native_note_moved(0, NATIVE_BYTES / 4);
        if (native_note_select(&ctx, 1))
            v1 = native_note_moved(1, 256);
        if (!native_note_select(&ctx, 0))
            return -1;
    }
    if (p.state == ALI_SYNTH_FRESH)
        return 0;
    stopped = ali_synth_stop(&p, &native_note_ops, &ctx);
    if (!stopped || !ali_synth_eq(&native_note_ops, &ctx, 0x98, 2, 0))
        return -1;
    return v0 && v1;
}

/* Snapshot hardware after START, while IRQ11 is still masked. The
 * emulated DSP does not need to be active for the physical ring to run.
 * This opt-in report never acknowledges interrupts or writes a port. */
#define NATIVE_FENCE_SAMPLES 8U
struct native_fence_point {
    uint32_t before, after, run_before, run_after;
    uint8_t voice_before, voice_after, usable;
    uint16_t cursor;
};

struct native_kick {
    uint32_t running, enabled, pending, misc, cir, global, volume, ticks;
    uint32_t lba, eso_delta;
    uint16_t first, last;
    unsigned cursor_moved, fence_count;
    struct native_fence_point fence[NATIVE_FENCE_SAMPLES];
};

/* Existing /FALITRACE startup sampling only. This bracket assumes
 * neither one timer tick per frame nor an acknowledged PCI drain. */
static void native_fence_point(struct native_fence_point *p, uint32_t before)
{
    p->before = before;
    p->run_before = inpd(NATIVE_BASE + START);
    p->voice_before = (uint8_t)(inpd(NATIVE_BASE + CIR) & 0x1fU);
    p->cursor = p->voice_before == 0 ? inpw(NATIVE_BASE + CSO + 2) : 0xffffU;
    p->voice_after = (uint8_t)(inpd(NATIVE_BASE + CIR) & 0x1fU);
    p->run_after = inpd(NATIVE_BASE + START);
    p->after = inpd(NATIVE_BASE + STIMER);
    p->usable = p->before != UINT32_MAX && p->after != UINT32_MAX &&
        p->after - p->before < 256U && p->run_before != UINT32_MAX &&
        p->run_before == p->run_after && (p->run_after & 1U) &&
        p->voice_before == 0 && p->voice_after == 0 &&
        p->cursor < NATIVE_BYTES / 4;
}

static void native_kick_sample(struct native_kick *k)
{
    uint32_t start = inpd(NATIVE_BASE + STIMER);
    unsigned i;
    uint32_t next_sample = 0;
    k->fence_count = 0;
    k->first = k->last = 0xffff;
    if ((inpd(NATIVE_BASE + CIR) & 0x1f) == 0)
        k->first = k->last = inpw(NATIVE_BASE + CSO + 2);
    for (i = 0; i < 32768; ++i) {
        uint32_t now = inpd(NATIVE_BASE + STIMER);
        if (start == UINT32_MAX || now == UINT32_MAX ||
            (now - start) >= 0x80000000UL)
            break;
        k->ticks = now - start;
        if ((inpd(NATIVE_BASE + CIR) & 0x1f) == 0) {
            k->last = inpw(NATIVE_BASE + CSO + 2);
            if (k->first < NATIVE_BYTES / 4 && k->last < NATIVE_BYTES / 4 &&
                k->last != k->first)
                k->cursor_moved = 1;
        } else {
            k->last = 0xffff;
        }
        if (k->ticks >= 2048)
            break;
        if (k->fence_count < NATIVE_FENCE_SAMPLES && k->ticks >= next_sample) {
            native_fence_point(&k->fence[k->fence_count++], now);
            next_sample = k->ticks + 256U;
        }
    }
    k->cir = inpd(NATIVE_BASE + CIR);
    k->lba = k->eso_delta = UINT32_MAX;
    if ((k->cir & 0x1f) == 0) {
        k->lba = inpd(NATIVE_BASE + LBA);
        k->eso_delta = inpd(NATIVE_BASE + ESO_DELTA);
        if ((inpd(NATIVE_BASE + CIR) & 0x1f) != 0)
            k->lba = k->eso_delta = UINT32_MAX;
    }
    k->running = inpd(NATIVE_BASE + START);
    k->enabled = inpd(NATIVE_BASE + AINTEN);
    k->pending = inpd(NATIVE_BASE + AINT);
    k->misc = inpd(NATIVE_BASE + MISCINT);
    k->global = inpd(NATIVE_BASE + NATIVE_GLOBAL);
    k->volume = inpd(NATIVE_BASE + NATIVE_VOLUME);
}

static struct native_kick native_kick_snapshot;
static int native_kick_captured;

#define KICK_WORDS(x) (unsigned)((x) >> 16), (unsigned)((x) & 0xffffU)

void ferric_native_kick_capture(void *h)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    if (!ferric_native_trace_requested || !ferric_native_selected(h))
        return;
    c = aui->card_private_data;
    if (!c->adapter.started || !native_irq_masked(c))
        return;
    native_kick_sample(&native_kick_snapshot);
    native_kick_captured = 1;
}

void ferric_native_kick_report(void)
{
    const struct native_kick *k = &native_kick_snapshot;
    unsigned i;
    if (!native_kick_captured)
        return;
    printf("ALIKICK: cso=%04x/%04x moved=%u ticks=%04x%04x run=%04x%04x\n",
           (unsigned)k->first, (unsigned)k->last, k->cursor_moved,
           KICK_WORDS(k->ticks), KICK_WORDS(k->running));
    printf("ALIKICK: irq-enable=%04x%04x pending=%04x%04x misc=%04x%04x cir=%04x%04x\n",
           KICK_WORDS(k->enabled), KICK_WORDS(k->pending),
           KICK_WORDS(k->misc), KICK_WORDS(k->cir));
    printf("ALIKICK: global=%04x%04x volume=%04x%04x\n",
           KICK_WORDS(k->global), KICK_WORDS(k->volume));
    printf("ALIKICK: lba=%04x%04x eso_delta=%04x%04x\n",
           KICK_WORDS(k->lba), KICK_WORDS(k->eso_delta));
    for (i = 0; i < k->fence_count; ++i) {
        const struct native_fence_point *p = &k->fence[i];
        printf("ALIFENCE: n=%u t=%04x%04x/%04x%04x cso=%04x sel=%u/%u run=%04x%04x/%04x%04x valid=%u\n",
               i, KICK_WORDS(p->before), KICK_WORDS(p->after), (unsigned)p->cursor,
               (unsigned)p->voice_before, (unsigned)p->voice_after,
               KICK_WORDS(p->run_before), KICK_WORDS(p->run_after),
               (unsigned)p->usable);
    }
}
#undef KICK_WORDS

int ferric_native_playing(void *h)
{
    struct audioout_info_s *aui = h;
    struct native_card *c;
    if (!ferric_native_selected(h))
        return 0;
    c = aui->card_private_data;
    if (!c->adapter.started)
        return 0;
    aui->card_infobits |= AUI_CARDINFOBIT_PLAYING;
    return 1;
}

#include "ali_hw_midi.c"
