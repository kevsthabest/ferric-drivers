/* SPDX-License-Identifier: GPL-2.0-only */
/* Foreground only; include after the pinned TinySoundFont implementation. */
#include "ali_sf_bank.h"

struct job { uint8_t row[ASB_ROW]; uint32_t start, end; unsigned frames, step; };

static void u16(uint8_t *p, unsigned n) { p[0] = (uint8_t)n; p[1] = (uint8_t)(n >> 8); }
static void u32(uint8_t *p, uint32_t n) { u16(p,n); u16(p+2,n >> 16); }
static int
#ifdef __WATCOMC__
__watcall
#endif
job_order(const void *a, const void *b)
{
    uint32_t x = asb_id(((const struct job *)a)->row), y = asb_id(((const struct job *)b)->row);
    return x < y ? -1 : x != y;
}
struct asb_location { int preset, region; };

/* Shared by the converter and inspector so size and layout rules agree. */
static const char *asb_plan_checked(const tsf *font, struct job *jobs,
                                    unsigned capacity, uint32_t byte_limit,
                                    unsigned *count, uint32_t *bytes,
                                    struct asb_location *where)
{
    unsigned n = 0, j, k, i;
    uint32_t size;
    int p, r;
    for (p = 0; p < font->presetNum; ++p) {
        const struct tsf_preset *preset = &font->presets[p];
        if (where) { where->preset = p; where->region = -1; }
        if (preset->bank > 128 || preset->preset > 127) return "unsupported preset number";
        for (r = 0; r < preset->regionNum; ++r) {
            const struct tsf_region *z = &preset->regions[r];
            int loop = z->loop_mode != TSF_LOOPMODE_NONE;
            uint32_t start = loop ? z->loop_start : z->offset;
            uint32_t end = loop ? z->loop_end + 1U : z->end;
            struct job *a;
            if (where) where->region = r;
            if (n == capacity) return "bank region limit";
            if (z->offset > start || end > z->end || end <= start || end - start < 4)
                return "unsupported sample or loop extent";
            if (z->lokey > z->hikey || z->hikey > 127 ||
                z->lovel > z->hivel || z->hivel > 127)
                return "unsupported key or velocity range";
            if (!z->sample_rate || z->pitch_keycenter < 0 || z->pitch_keycenter > 127)
                return "unsupported sample rate or root key";
            a = &jobs[n++];
            a->start = start; a->end = end; a->step = 1;
            while ((end - start - 1U) / a->step >= 65536UL)
                a->step *= 2;
            a->frames = (end - start - 1U) / a->step + 1U;
            u16(a->row, preset->bank); a->row[2] = (uint8_t)preset->preset;
            a->row[3] = z->lokey; a->row[4] = z->hikey;
            a->row[5] = z->lovel; a->row[6] = z->hivel; a->row[7] = (uint8_t)loop;
            u16(a->row + 12, a->frames - 1);
            for (k = z->lokey; k <= z->hikey; ++k) {
                double cents = ((double)k - z->pitch_keycenter) * z->pitch_keytrack +
                               100.0 * z->transpose + z->tune;
                double v = (double)z->sample_rate / a->step * (4096.0 / 48000.0) * pow(2.0,cents / 1200.0);
                if (!(v >= 0.0 && v <= 1.0e50)) return "unsupported pitch calculation";
                v = v < 1.0 ? 1.0 : v > 65535.0 ? 65535.0 : v;
                u16(a->row + 16 + k * 2, (unsigned)(v + 0.5));
            }
        }
    }
    if (where) { where->preset = -1; where->region = -1; }
    if (!n) return "no playable regions";
    qsort(jobs, n, sizeof(jobs[0]), job_order);
    size = ASB_HEADER + (uint32_t)n * ASB_ROW;
    for (i = 0; i < n; ++i) {
        for (j = 0; j < i; ++j)
            if (jobs[i].start == jobs[j].start && jobs[i].end == jobs[j].end &&
                jobs[i].step == jobs[j].step) break;
        if (j < i) u32(jobs[i].row + 8, asb_u32(jobs[j].row + 8));
        else {
            uint32_t sample_bytes = ((jobs[i].frames * 2UL + 3UL) & ~3UL) + ASB_PAD;
            if (size > byte_limit || sample_bytes > byte_limit - size)
                return "compiled bank byte limit";
            u32(jobs[i].row + 8, size);
            size += sample_bytes;
        }
    }
    *count = n;
    *bytes = size;
    return NULL;
}

static int asb_plan(const tsf *font, struct job *jobs, unsigned *count, uint32_t *bytes)
{
    return !asb_plan_checked(font,jobs,ASB_MAX_ROWS,ASB_MAX_BYTES,count,bytes,NULL);
}

static int asb_emit_rows(const tsf *font, const struct job *jobs, unsigned n,
                         uint8_t *bytes, uint32_t size, unsigned max_rows)
{
    unsigned i,k;
    memset(bytes,0,size);
    memcpy(bytes,"ASB1",4); u32(bytes+4,size); u32(bytes+8,n);
    for (i = 0; i < n; ++i) {
        uint8_t *pcm = bytes + asb_u32(jobs[i].row + 8);
        memcpy(bytes + ASB_HEADER + i * ASB_ROW,jobs[i].row,ASB_ROW);
        for (k = 0; k < jobs[i].frames; ++k) {
            unsigned step = jobs[i].step, m;
            uint32_t sample = jobs[i].start + k * step;
            double v = 0.0;
            if (step > jobs[i].end - sample)
                step = jobs[i].end - sample;
            for (m = 0; m < step; ++m)
                v += font->fontSamples[sample + m];
            v /= step;
            if (!(v >= -1.0e30 && v <= 1.0e30)) return 0;
            v = v < -1.0f ? -1.0f : v > 0.999969f ? 0.999969f : v;
            u16(pcm + k * 2,(uint16_t)(int16_t)(v * 32768.0f));
        }
    }
    return asb_validate_rows(bytes,size,max_rows);
}

static int asb_emit(const tsf *font, const struct job *jobs, unsigned n,
                    uint8_t *bytes, uint32_t size)
{
    return asb_emit_rows(font,jobs,n,bytes,size,ASB_MAX_ROWS);
}
