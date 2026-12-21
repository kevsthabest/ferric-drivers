/* SPDX-License-Identifier: GPL-2.0-only */
#include "ali_midi_bank.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static uint32_t hash_byte(uint32_t h, unsigned b)
{
    return (h ^ (b & 255U)) * UINT32_C(16777619);
}
int main(void)
{
    uint8_t buf[ALI_BUILTIN_BYTES + 2];
    const unsigned bends[] = {0,8191,8192,10000,16383};
    uint32_t hash = UINT32_C(2166136261);
    unsigned ch, p, d, n, i;
    memset(buf,0x6a,sizeof buf);
    assert(!ali_builtin_bank(0, ALI_BUILTIN_BYTES));
    assert(!ali_builtin_bank(buf+1, ALI_BUILTIN_BYTES - 1));
    for (i=0;i<sizeof buf;++i) assert(buf[i]==0x6a);
    assert(ali_builtin_bank(buf+1, ALI_BUILTIN_BYTES));
    assert(buf[0]==0x6a && buf[sizeof buf-1]==0x6a);
    for (i=0;i<ALI_BUILTIN_BYTES;++i) hash=hash_byte(hash,buf[i+1]);
    for (ch=0;ch<16;++ch)
        for (p=0;p<128;++p)
            hash=hash_byte(hash,ali_builtin_wave(ch==9,p));
    for (d=0;d<2;++d)
        for (n=0;n<128;++n)
            for (i=0;i<sizeof bends/sizeof bends[0];++i) {
                uint16_t v=ali_builtin_delta(n,bends[i],d);
                hash=hash_byte(hash,v);
                hash=hash_byte(hash,v>>8);
            }
    /* Cross-checked against an independent transcription of the old Rust
     * bank and pitch functions: all wave bytes, programs and pitch cases. */
    assert(hash == UINT32_C(0x101632b3));
    puts("ALi built-in wavetable bank: pass");
    return 0;
}
