/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_SPLIT_WITNESS_H
#define FERRIC_SPLIT_WITNESS_H
#include <stdint.h>
static int ferric_split_forward(uint32_t old_tick,uint32_t old_pos,uint32_t old_ioc,
                                uint32_t tick,uint32_t pos,uint32_t ioc)
{
    uint32_t delta = (pos-old_pos)&65535UL;
    return old_pos<65536UL && pos<65536UL && !(pos&3) &&
           tick-old_tick<=1 && ioc>old_ioc && delta && delta<=4096UL;
}
#endif
