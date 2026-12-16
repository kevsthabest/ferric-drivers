/* SPDX-License-Identifier: GPL-2.0-only */
/* Included by TSF.C, with the pinned parser's internals and allocator.
 * Unlike VMPU_Init, this never creates a resident software renderer. */
#include "sf2ali_core.h"

int ferric_sf_compile(struct tsf_stream *stream,
                      uint8_t *(*allocate)(uint32_t),
                      unsigned *bytes)
{
    struct job *jobs = NULL;
    tsf *font;
    unsigned n;
    uint32_t size;
    int ok = 0;
#if ALLOCOPT
    char saved_alloc = bOpt;
    /* Don't strand temporary parser allocations in the software TSF arena. */
    bOpt = 0;
#endif
    font = tsf_load(stream);
    if (font) {
        jobs = tsfimpl_malloc(ASB_MAX_ROWS * sizeof(*jobs));
        if (jobs) {
            memset(jobs,0,ASB_MAX_ROWS * sizeof(*jobs));
            if (asb_plan(font,jobs,&n,&size)) {
                uint8_t *output = allocate(size);
                if (output && asb_emit(font,jobs,n,output,size)) {
                    *bytes = size;
                    ok = 1;
                }
            }
            tsfimpl_free(jobs);
        }
        tsf_close(font);
    }
#if ALLOCOPT
    bOpt = saved_alloc;
#endif
    return ok;
}
