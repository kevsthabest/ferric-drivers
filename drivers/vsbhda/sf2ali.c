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
