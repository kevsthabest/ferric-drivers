/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include "split_witness.h"
int main(void)
{
    assert(ferric_split_forward(7,0xf800,9,8,0,10)); /* bounded wrap */
    assert(!ferric_split_forward(7,2048,9,7,2048,9)); /* idle */
    assert(!ferric_split_forward(7,2048,9,7,0xffffffffUL,10)); /* stopped/invalid */
    assert(!ferric_split_forward(7,2048,9,14,4096,10)); /* lap ambiguity */
    assert(!ferric_split_forward(7,2048,9,8,4096,9)); /* no accepted IOC */
    assert(!ferric_split_forward(7,2048,9,8,10240,10)); /* skipped progress */
    return 0;
}
