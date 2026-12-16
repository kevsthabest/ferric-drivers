/* SPDX-License-Identifier: GPL-2.0-only */
/* ASB1: read-only normalized PCM/region bank. Little-endian on disk. */
#ifndef FERRIC_ALI_SF_BANK_H
#define FERRIC_ALI_SF_BANK_H
#include <stdint.h>
#define ASB_HEADER 12U
#define ASB_ROW 272U
#define ASB_DEFAULT_MIB 24U
#define ASB_LARGE_MIB 32U
#define ASB_DEFAULT_BYTES (24UL * 1024UL * 1024UL)
#define ASB_MAX_BYTES (32UL * 1024UL * 1024UL)
#define ASB_MAX_ROWS 2048U
#define ASB_PAD 64U
static unsigned asb_u16(const uint8_t *p)
{
    return p[0] | ((unsigned)p[1] << 8);
}
static uint32_t asb_u32(const uint8_t *p)
{
    return (uint32_t)asb_u16(p) | ((uint32_t)asb_u16(p + 2) << 16);
}
static uint32_t asb_id(const uint8_t *r)
{
    return (uint32_t)asb_u16(r) * 128U + r[2];
}
static const uint8_t *asb_row(const uint8_t *p, unsigned i)
{
    return p + ASB_HEADER + (uint32_t)i * ASB_ROW;
}
static int asb_validate_rows(const uint8_t *p, uint32_t bytes, unsigned max_rows)
{
    unsigned i, k, rows, same = 0;
    uint32_t last = 0, data;
    if (!p || bytes < ASB_HEADER || bytes > ASB_MAX_BYTES ||
        p[0] != 'A' || p[1] != 'S' || p[2] != 'B' || p[3] != '1' ||
        asb_u32(p + 4) != bytes)
        return 0;
    rows = asb_u32(p + 8);
    if (!rows || rows > max_rows)
        return 0;
    data = ASB_HEADER + (uint32_t)rows * ASB_ROW;
    if (bytes < data)
        return 0;
    for (i = 0; i < rows; ++i) {
        const uint8_t *r = asb_row(p, i);
        uint32_t id = asb_id(r), pos = asb_u32(r + 8);
        uint32_t extent = ((uint32_t)asb_u16(r + 12) + 1U) * 2U;
        if (asb_u16(r) > 128 || r[2] > 127 || r[3] > r[4] ||
            r[4] > 127 || r[5] > r[6] || r[6] > 127 || r[7] > 1 ||
            r[14] != 0 || r[15] != 0 || extent < 8 ||
            (pos & 3U) || pos < data || pos > bytes ||
            extent + ASB_PAD > bytes - pos || (i && id < last))
            return 0;
        same = (i && id == last) ? same + 1 : 1;
        if (same > 128)
            return 0;
        last = id;
        for (k = r[3]; k <= r[4]; ++k)
            if (!asb_u16(r + 16 + k * 2))
                return 0;
    }
    return 1;
}
static int asb_validate(const uint8_t *p, uint32_t bytes)
{
    return asb_validate_rows(p,bytes,ASB_MAX_ROWS);
}
static int asb_layers(const uint8_t *p, unsigned bank, unsigned program,
                      unsigned key, unsigned vel, uint16_t *out, unsigned max)
{
    unsigned lo = 0, hi = asb_u32(p + 8), count = hi, n = 0;
    uint32_t id = (uint32_t)bank * 128 + program;
    while (lo < hi) {
        unsigned m = lo + (hi - lo) / 2;
        if (asb_id(asb_row(p,m)) < id) lo = m + 1; else hi = m;
    }
    for (; lo < count; ++lo) {
        const uint8_t *r = asb_row(p,lo);
        if (asb_id(r) != id) break;
        if (key >= r[3] && key <= r[4] && vel >= r[5] && vel <= r[6]) {
            if (n == max) return -1;
            out[n++] = (uint16_t)lo;
        }
    }
    return (int)n;
}
#endif
