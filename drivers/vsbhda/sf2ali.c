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
#define TRIAL_ROWS 4096U

static const char *inspect_reason(unsigned long long input, unsigned long long total,
                                  unsigned long long largest, uint32_t projected,
                                  const char *layout, uint32_t limit, unsigned max_rows)
{
    if (input > limit) return "input file byte limit";
    if (total > max_rows) return max_rows == TRIAL_ROWS ?
        "bank region limit (4096)" : "bank region limit (2048)";
    if (layout) return layout;
    if (projected > limit) return "compiled bank byte limit";
    if (largest > 128) return "preset region limit (128)";
    return NULL;
}

static void print_label(const char *name)
{
    unsigned i;
    for (i = 0; i < 20 && name[i]; ++i) {
        unsigned c = (unsigned char)name[i];
        putchar(c >= 32 && c < 127 ? (int)c : '?');
    }
}

static void inspect_location(const tsf *font, struct asb_location where)
{
    const struct tsf_preset *p;
    if (where.preset < 0) return;
    p = &font->presets[where.preset];
    printf("Layout failure: bank %u, program %u, preset \"",p->bank,p->preset);
    print_label(p->presetName);
    putchar('"');
    if (where.region >= 0) {
        const struct tsf_region *z = &p->regions[where.region];
        printf(", flattened region %d",where.region + 1);
#ifdef SF2ALI_SAMPLE_ORIGIN
        printf(", sample #%u \"",z->sf2ali_sample_id);
        print_label(z->sf2ali_sample_name);
        putchar('"');
#endif
        printf(", sample frames [%u,%u), loop start %u, loop end %u (inclusive), loop mode %d",
               z->offset,z->end,z->loop_start,z->loop_end,z->loop_mode);
    }
    putchar('\n');
}

static int inspect_font(const char *path, unsigned max_rows)
{
    FILE *file = fopen(path, "rb");
    long input;
    tsf *font;
    unsigned long long total = 0, largest = 0;
    unsigned long long *counts;
    unsigned bank = 0, program = 0, n = 0;
    uint32_t size = 0;
    const char *layout = NULL, *r24, *r32;
    int i, complete_ids = 1;
    struct job *jobs = NULL;
    uint8_t *encoded = NULL;
    struct asb_location where = {-1,-1};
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
        else layout = asb_plan_checked(font,jobs,(unsigned)total,UINT32_MAX,&n,&size,&where);
    }
    if (layout) {
        printf("Projected ASB: unavailable (%s)\n",layout);
        inspect_location(font,where);
    }
    else printf("Projected ASB: %lu bytes\n",(unsigned long)size);
    r24 = inspect_reason((unsigned long long)input,total,largest,size,layout,ASB_DEFAULT_BYTES,max_rows);
    r32 = inspect_reason((unsigned long long)input,total,largest,size,layout,ASB_MAX_BYTES,max_rows);
    if (!r32) {
        encoded = malloc(size);
        if (!encoded || !asb_emit_rows(font,jobs,n,encoded,size,max_rows)) {
            r32 = encoded ? "compiled bank validation failed" : "cannot allocate validation buffer";
            if (!r24) r24 = r32;
        }
    }
    if (max_rows == TRIAL_ROWS)
        puts("Host-only 4096-region trial; current DOS driver still limits banks to 2048.");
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
        return inspect_font(argv[2],ASB_MAX_ROWS);
    if (argc == 3 && !strcmp(argv[1],"--trial4096"))
        return inspect_font(argv[2],TRIAL_ROWS);
    if (argc != 3) {
        fputs("Usage: sf2ali input.sf2 new.asb\n"
              "       sf2ali --inspect input.sf2\n"
              "       sf2ali --trial4096 input.sf2\n", stderr);
        return 2;
    }
    font = tsf_load_filename(argv[1]);
    if (!font) { fputs("Cannot load SF2\n", stderr); return 1; }
    ok = export_bank(font,argv[2]);
    tsf_close(font);
    if (!ok) fputs("Bank outside supported layout/size, or cannot create output\n",stderr);
    return ok ? 0 : 1;
}
