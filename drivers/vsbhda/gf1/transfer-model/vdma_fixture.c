/* SPDX-License-Identifier: GPL-2.0-only */
/* Disposable host bus fixture; not used by a DOS/native launcher. */
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "shim.h"
#include "candidate.c"
#include "guest.h"
#include "transfer.h"

enum { WBASE = 0x20000, WLENGTH = 65536 };
enum { DMA_TC = 8, GF1_TC = 0x40 };
static uint8_t guest[WLENGTH], dram[GF1_RAM_BYTES], expected[GF1_RAM_BYTES];
static PORT_TRAP_HANDLER portmap[256];
static uint8_t envelope[256];
static unsigned forwarded, physical_pic_or_dma3;
static uint32_t epoch;
static unsigned programmed;
static bool launch;
static uint16_t dst_paragraph;
static uint8_t ctrl;
static struct gf1_guest gf;
static struct gf1t_transfer tx;

int VSB_GetDMA(void) { return 1; }
int VSB_Running(void) { return 1; }
void *NearPtr(uint32_t addr) { (void)addr; assert(0); return NULL; }
void __dpmi_physical_address_mapping(__dpmi_meminfo *p) { (void)p; assert(0); }
void __dpmi_free_physical_address_mapping(__dpmi_meminfo *p) { (void)p; assert(0); }
uint8_t UntrappedIO_IN(uint16_t p) { return p==8 ? 4 : 0; }
void UntrappedIO_OUT(uint16_t p, uint8_t v)
{
    ++forwarded;
    if (p==0x20 || p==0x21 || p==0xa0 || p==0xa1 ||
        p==6 || p==7 || p==0x82 ||
        ((p==0x0a || p==0x0b) && (v&3)==3)) ++physical_pic_or_dma3;
}
void PTRAP_AddRange(uint16_t port, unsigned mask, const PORT_TRAP_HANDLER *fn)
{
    for (;mask;mask>>=1,++port) {
        assert(port<256 && !envelope[port]);
        envelope[port]=1;
        if (mask&1) portmap[port]=*fn++;
    }
}
static void outs(uint16_t p, uint8_t v)
{
    assert(portmap[p]);
    portmap[p](p,v,TRAPF_OUT);
    /* Track complete writes using the real shared low-controller phase. */
    switch (p) {
    case 6:
    case 7:
        ++epoch;
        if (!vdma.FlipFlop[0]) programmed |= p==6 ? 1u : 2u;
        else programmed &= p==6 ? ~1u : ~2u;
        break;
    case 0x82: ++epoch; programmed |= 4u; break;
    case 0x0b:
        if ((v&3)==3) { ++epoch; programmed |= 8u; }
        break;
    case 0x0d: ++epoch; programmed=0; break;
    }
}
static uint8_t ins(uint16_t p) { assert(portmap[p]); return portmap[p](p,0,0); }
static void pair(uint16_t p,unsigned value)
{
    outs(p,(uint8_t)value); outs(p,(uint8_t)(value>>8));
}
static bool source_read(void *opaque, uint32_t offset, uint8_t *v)
{
    const uint8_t *window=opaque;
    uint32_t base=VDMA_GetBase(3), pos=VDMA_GetPos(3);
    if (offset>=WLENGTH || base<WBASE || base-WBASE>=WLENGTH ||
        pos>=WLENGTH-(base-WBASE) || offset!=base-WBASE+pos ||
        VDMA_GetCount(3)<=0 || VDMA_IsMasked(3)) return false;
    *v=window[offset];
    assert(VDMA_UpdatePos(3,1)==pos+1);
    return true;
}
static unsigned tick(unsigned budget)
{
    unsigned before=forwarded;
    unsigned copied=gf1t_pump(&tx,epoch,VDMA_IsMasked(3)!=0,false,budget);
    assert(forwarded==before);
    return copied;
}
static int no_claim(void *ctx, unsigned port) { (void)ctx; (void)port; return 0; }
static void outg(unsigned port, unsigned width, uint16_t v)
{
    assert(gf1_guest_access(&gf,port,width,1,&v));
    if (port!=0x345 && !(port==0x344 && width==2)) return;
    switch (gf.core.selected) {
    case 0x42: dst_paragraph=gf.core.data; ++epoch; break;
    case GF1_RESET:
        if (!(gf.core.reset&1)) {
            (void)gf1t_pump(&tx,epoch,false,true,0);
            if (tx.state==GF1T_DONE) (void)gf1t_take_tc(&tx,tx.generation);
            ++epoch; programmed=0; dst_paragraph=0; ctrl=0;
        }
        break;
    case 0x41: {
        uint32_t base=VDMA_GetBase(3);
        int32_t count=VDMA_GetCount(3);
        uint8_t reg=(uint8_t)(gf.core.data>>8);
        struct gf1t_program desc;
        launch=false;
        if (!(reg&1)) {
            (void)gf1t_pump(&tx,epoch,false,true,0);
            ctrl=0;
            break;
        }
        if (!(gf.core.reset&1) || count<=0 || count>65536 ||
            VDMA_GetPos(3)!=0 || (vdma.Complete&DMA_TC)) break;
        desc=(struct gf1t_program){
            .generation=epoch, .page=(uint8_t)(base>>16), .address=(uint16_t)base,
            .count_minus_one=(uint16_t)(count-1), .dram_paragraph=dst_paragraph,
            .mode=(uint8_t)(vdma.Modes[3]|3),
            .control=reg, .programmed=programmed==15, .masked=VDMA_IsMasked(3)!=0
        };
        launch=gf1t_begin(&tx,desc);
        if (launch) { ctrl=reg; programmed=0; }
        break;
    }
    }
}
static uint8_t gf1_status(void)
{
    uint16_t discarded=0;
    uint8_t value=ctrl;
    outg(0x343,1,0x41);
    assert(gf1_guest_access(&gf,0x345,1,0,&discarded));
    if (gf1t_take_tc(&tx,tx.generation)) { ctrl&=(uint8_t)~1u; value=ctrl|GF1_TC; }
    return value;
}
static void program_8237(uint32_t source,unsigned bytes)
{
    outs(0x0a,7); outs(0x0c,0); pair(6,source&0xffffu); pair(7,bytes-1);
    outs(0x82,(uint8_t)(source>>16)); outs(0x0b,0x4b); outs(0x0a,3);
}
static void start_gf1(unsigned dest,int word)
{
    outg(0x343,1,0x42); outg(0x344,2,(uint16_t)(dest>>4));
    outg(0x343,1,0x41);
    if (word) outg(0x344,2,0x2100); else outg(0x345,1,0x21);
}
static uint32_t fnv(const uint8_t *p,unsigned n)
{
    uint32_t hash=UINT32_C(2166136261);
    while(n--) hash=(hash^*p++)*UINT32_C(16777619);
    return hash;
}
static void load_sample(unsigned src,unsigned dst,unsigned n,int word)
{
    unsigned total=0;
    program_8237(WBASE+src,n);
    start_gf1(dst,word);
    assert(launch && tx.state==GF1T_ACTIVE && (gf1_status()&1));
    total=tick(9999);
    assert(total==GF1T_SLICE && !(ins(8)&DMA_TC));
    outs(0x0a,7); assert(tick(256)==0 && VDMA_GetPos(3)==total); outs(0x0a,3);
    while (tx.state==GF1T_ACTIVE) {
        unsigned copied=tick(9999);
        assert(copied && copied<=GF1T_SLICE);
        total+=copied;
    }
    assert(tx.state==GF1T_DONE && total==n && VDMA_GetPos(3)==n);
    assert((gf1_status()&0x41)==GF1_TC && !(gf1_status()&0x41));
    assert((ins(8)&DMA_TC) && !(ins(8)&DMA_TC));
    memcpy(expected+dst,guest+src,n);
    assert(!memcmp(dram,expected,sizeof dram) && fnv(dram+dst,n)==fnv(guest+src,n));
    printf("GF1BUS: %u bytes copied, checksum=%08lx\n",n,(unsigned long)fnv(dram+dst,n));
}

int main(void)
{
    const struct gf1t_fixture fixture={WBASE,WLENGTH,dram,sizeof dram,source_read,guest};
    unsigned i;
    FerricGus_SharedDMA_Enable();
    VDMA_PortTrap(1,5);
    assert(portmap[6] && portmap[7] && portmap[0x82]);
    assert(gf1_guest_init(&gf,1,no_claim,NULL,dram,sizeof dram));
    assert(gf1t_init(&tx,fixture));
    for(i=0;i<sizeof guest;++i) guest[i]=(uint8_t)((i*37u)^(i>>5)^165u);
    memset(dram,0xa6,sizeof dram); memcpy(expected,dram,sizeof dram);
    outg(0x343,1,GF1_RESET); outg(0x345,1,7); outg(0x345,1,7);

    outs(0x0c,0); pair(2,0x1122); pair(3,31); outs(0x83,1);
    assert(VDMA_GetBase(1)==0x11122 && VDMA_GetCount(1)==32);
    assert(VDMA_UpdatePos(1,5)==5);
    load_sample(0x100,0x200,4097,1);
    assert(VDMA_GetBase(1)==0x11122 && VDMA_GetPos(1)==5 && VDMA_GetCount(1)==27);
    assert(VDMA_UpdatePos(1,3)==8);
    load_sample(0x2200,0x8000,8195,0);
    load_sample(0xb100,0x90000,1025,1);
    assert(VDMA_GetBase(1)==0x11122 && VDMA_GetPos(1)==8 && VDMA_GetCount(1)==24);

    program_8237(WBASE+0x100,513); start_gf1(0x30000,1);
    assert(launch && tick(5)==5);
    outs(0x82,(uint8_t)(WBASE>>16)); /* same numerical page, new programming epoch */
    assert(tick(256)==0 && tx.state==GF1T_CANCELED && !(ins(8)&DMA_TC));
    assert(!gf1t_take_tc(&tx,tx.generation));
    memcpy(expected+0x30000,guest+0x100,5);
    assert(!memcmp(dram,expected,sizeof dram));

    assert(VDMA_UpdatePos(1,24)==32);
    assert((ins(8)&2) && !(ins(8)&2)); /* SB has its own terminal count */
    assert(!physical_pic_or_dma3);
    puts("GF1BUS: ordinary DMA3/GF1 register writes, repeatable upload, isolated SB DMA1, no IRQ delivery PASS");
    return 0;
}
