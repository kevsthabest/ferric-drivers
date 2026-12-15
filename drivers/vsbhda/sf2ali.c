/* SPDX-License-Identifier: GPL-2.0-only */
/* Foreground host converter. Build with the pinned VSBHDA TinySoundFont. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define TSF_IMPLEMENTATION
#include "TSF.H"
#include "ali_sf_bank.h"

struct job { uint8_t row[ASB_ROW]; uint32_t start, end; unsigned frames, step; };
static struct job jobs[ASB_MAX_ROWS];
static void u16(uint8_t *p, unsigned n) { p[0] = (uint8_t)n; p[1] = (uint8_t)(n >> 8); }
static void u32(uint8_t *p, uint32_t n) { u16(p,n); u16(p+2,n >> 16); }
static int job_order(const void *a, const void *b)
{
    uint32_t x = asb_id(((const struct job *)a)->row), y = asb_id(((const struct job *)b)->row);
    return x < y ? -1 : x != y;
}
static int export_bank(const tsf *font, const char *name)
{
    unsigned n = 0, j, k, i;
    uint32_t size;
    uint8_t *bytes;
    int p, r;
    FILE *out;
    for (p = 0; p < font->presetNum; ++p) {
        const struct tsf_preset *preset = &font->presets[p];
        if (preset->bank > 128 || preset->preset > 127) return 0;
        for (r = 0; r < preset->regionNum; ++r) {
            const struct tsf_region *z = &preset->regions[r];
            int loop = z->loop_mode != TSF_LOOPMODE_NONE;
            uint32_t start = loop ? z->loop_start : z->offset;
            uint32_t end = loop ? z->loop_end + 1U : z->end;
            struct job *a;
            if (n == ASB_MAX_ROWS || z->offset > start || end > z->end ||
                end <= start || end - start < 4 ||
                z->lokey > z->hikey || z->hikey > 127 || z->lovel > z->hivel ||
                z->hivel > 127 || !z->sample_rate ||
                z->pitch_keycenter < 0 || z->pitch_keycenter > 127)
                return 0;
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
                if (!isfinite(v)) return 0;
                v = v < 1.0 ? 1.0 : v > 65535.0 ? 65535.0 : v;
                u16(a->row + 16 + k * 2, (unsigned)(v + 0.5));
            }
        }
    }
    if (!n) return 0;
    qsort(jobs, n, sizeof(jobs[0]), job_order);
    size = ASB_HEADER + (uint32_t)n * ASB_ROW;
    for (i = 0; i < n; ++i) {
        for (j = 0; j < i; ++j)
            if (jobs[i].start == jobs[j].start && jobs[i].end == jobs[j].end &&
                jobs[i].step == jobs[j].step) break;
        if (j < i) u32(jobs[i].row + 8, asb_u32(jobs[j].row + 8));
        else {
            u32(jobs[i].row + 8, size);
            size += ((jobs[i].frames * 2U + 3U) & ~3U) + ASB_PAD;
            if (size > ASB_MAX_BYTES) return 0;
        }
    }
    bytes = calloc(1,size);
    if (!bytes) return 0;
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
            if (!isfinite(v)) { free(bytes); return 0; }
            v = v < -1.0f ? -1.0f : v > 0.999969f ? 0.999969f : v;
            u16(pcm + k * 2,(uint16_t)(int16_t)(v * 32768.0f));
        }
    }
    if (!asb_validate(bytes,size)) { free(bytes); return 0; }
    out = fopen(name,"wbx");
    if (!out) { free(bytes); return 0; }
    i = fwrite(bytes,1,size,out) == size;
    if (fclose(out)) i = 0;
    free(bytes);
    if (!i) { remove(name); return 0; }
    printf("ASB1: %u regions, %u bytes\n", n, (unsigned)size);
    return 1;
}
int main(int argc, char **argv)
{
    tsf *font;
    int ok;
    if (argc != 3) { fputs("Usage: sf2ali input.sf2 new.asb\n", stderr); return 2; }
    font = tsf_load_filename(argv[1]);
    if (!font) { fputs("Cannot load SF2\n", stderr); return 1; }
    ok = export_bank(font,argv[2]);
    tsf_close(font);
    if (!ok) fputs("Bank outside supported layout/size, or cannot create output\n",stderr);
    return ok ? 0 : 1;
}
