/* SPDX-License-Identifier: GPL-2.0-only */
/* Foreground host converter. Build with the pinned VSBHDA TinySoundFont. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define TSF_IMPLEMENTATION
#include "TSF.H"
#include "sf2ali_core.h"

static int export_bank(const tsf *font, const char *name)
{
    struct job *jobs = calloc(ASB_MAX_ROWS,sizeof(*jobs));
    uint8_t *bytes = NULL;
    uint32_t size;
    unsigned n;
    int ok = 0;
    FILE *out;
    if (!jobs || !asb_plan(font,jobs,&n,&size)) goto done;
    bytes = malloc(size);
    if (!bytes || !asb_emit(font,jobs,n,bytes,size)) goto done;
    out = fopen(name,"wbx");
    if (!out) goto done;
    ok = fwrite(bytes,1,size,out) == size;
    if (fclose(out)) ok = 0;
    if (!ok) remove(name);
    else printf("ASB1: %u regions, %u bytes\n",n,(unsigned)size);
done:
    free(bytes);
    free(jobs);
    return ok;
}
/* Bound scratch memory and the shared planner's sample deduplication work.
 * This is an inspection budget, not an additional driver admission limit. */
#define INSPECT_ROWS 16384U
#define PRESET_IDS (129U * 128U)

static const char *inspect_reason(unsigned long long input, unsigned long long total,
                                  unsigned long long largest, uint32_t projected,
                                  const char *layout, uint32_t limit,
                                  const char *bank_limit)
{
    if (input > limit) return "input file byte limit";
    if (total > ASB_MAX_ROWS) return bank_limit;
    if (layout) return layout;
    if (projected > limit) return "compiled bank byte limit";
    if (largest > 128) return "preset region limit (128)";
    return NULL;
}

static int inspect_font(const char *path)
{
    FILE *file = fopen(path, "rb");
    long input;
    tsf *font;
    unsigned long long total = 0, largest = 0;
    unsigned long long *counts;
    unsigned bank = 0, program = 0, n = 0;
    uint32_t size = 0;
    const char *layout = NULL, *r24, *r32;
    char bank_limit[48];
    int i, complete_ids = 1;
    struct job *jobs = NULL;
    uint8_t *encoded = NULL;
    if (!file) { fputs("Cannot open SF2\n", stderr); return 1; }
    if (fseek(file, 0, SEEK_END) || (input = ftell(file)) < 0) {
        fclose(file);
        fputs("Cannot measure SF2 input\n", stderr);
        return 1;
    }
    fclose(file);
    printf("SF2 input: %ld bytes\n",input);
    font = tsf_load_filename(path);
    if (!font) { fputs("REFUSED: TinySoundFont could not parse or allocate input\n", stderr); return 1; }
    counts = calloc(PRESET_IDS,sizeof(*counts));
    if (!counts) { tsf_close(font); fputs("Cannot allocate inspector counters\n", stderr); return 1; }
    for (i = 0; i < font->presetNum; ++i) {
        const struct tsf_preset *p = &font->presets[i];
        unsigned id;
        total += (unsigned)p->regionNum;
        if (p->bank > 128 || p->preset > 127) { complete_ids = 0; continue; }
        id = p->bank * 128U + p->preset;
        counts[id] += (unsigned)p->regionNum;
        if (counts[id] > largest) {
            largest = counts[id]; bank = p->bank; program = p->preset;
        }
    }
    printf("Flattened regions: %llu\n",total);
    if (complete_ids)
        printf("Largest preset: %llu regions (bank %u, program %u; zero-based)\n",
               largest,bank,program);
    else
        puts("Largest preset: unavailable (unsupported bank/program ID)");

    if (!total) layout = "no playable regions";
    else if (total > INSPECT_ROWS) layout = "inspector projection budget exceeded (16384 regions)";
    else {
        jobs = calloc((size_t)total,sizeof(*jobs));
        if (!jobs) layout = "cannot allocate inspector scratch memory";
        else layout = asb_plan_checked(font,jobs,(unsigned)total,UINT32_MAX,&n,&size);
    }
    if (layout) printf("Projected ASB: unavailable (%s)\n",layout);
    else printf("Projected ASB: %lu bytes\n",(unsigned long)size);
    snprintf(bank_limit,sizeof(bank_limit),"bank region limit (%u)",ASB_MAX_ROWS);
    r24 = inspect_reason((unsigned long long)input,total,largest,size,layout,ASB_DEFAULT_BYTES,bank_limit);
    r32 = inspect_reason((unsigned long long)input,total,largest,size,layout,ASB_MAX_BYTES,bank_limit);
    if (!r32) {
        encoded = malloc(size);
        if (!encoded || !asb_emit(font,jobs,n,encoded,size)) {
            r32 = encoded ? "compiled bank validation failed" : "cannot allocate validation buffer";
            if (!r24) r24 = r32;
        }
    }
    printf("24 MiB mode: %s%s\n",r24 ? "REFUSED: " : "PASS",r24 ? r24 : "");
    printf("32 MiB mode: %s%s\n",r32 ? "REFUSED: " : "PASS",r32 ? r32 : "");
    free(encoded);
    free(jobs);
    free(counts);
    tsf_close(font);
    return r32 ? 1 : 0;
}

int main(int argc, char **argv)
{
    tsf *font;
    int ok;
    if (argc == 3 && !strcmp(argv[1],"--inspect"))
        return inspect_font(argv[2]);
    if (argc != 3) {
        fputs("Usage: sf2ali input.sf2 new.asb\n"
              "       sf2ali --inspect input.sf2\n", stderr);
        return 2;
    }
    font = tsf_load_filename(argv[1]);
    if (!font) { fputs("Cannot load SF2\n", stderr); return 1; }
    ok = export_bank(font,argv[2]);
    tsf_close(font);
    if (!ok) fputs("Bank outside supported layout/size, or cannot create output\n",stderr);
    return ok ? 0 : 1;
}
