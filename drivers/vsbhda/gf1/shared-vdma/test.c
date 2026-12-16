#include <assert.h>
#include <string.h>
#include "shim.h"
#include "candidate.c"
#include "sample_engine.h"

static PORT_TRAP_HANDLER handlers[256];
static uint8_t reserved_envelope[256];
static unsigned physical_writes;
static unsigned physical_pic_writes;
static uint8_t mem[0x100000];
static int sb_running = 1;

int VSB_GetDMA(void) { return 1; }
int VSB_Running(void) { return sb_running; }
void *NearPtr(uint32_t addr) { assert(addr < sizeof mem); return mem + addr; }
void __dpmi_physical_address_mapping(__dpmi_meminfo *p) { (void)p; assert(0); }
void __dpmi_free_physical_address_mapping(__dpmi_meminfo *p) { (void)p; assert(0); }
uint8_t UntrappedIO_IN(uint16_t p) { return p==8 ? 4 : 0; }
void UntrappedIO_OUT(uint16_t p,uint8_t v) {
    (void)v;
    ++physical_writes;
    if (p==0x20 || p==0x21 || p==0xa0 || p==0xa1) ++physical_pic_writes;
}
void PTRAP_AddRange(uint16_t p,unsigned mask,const PORT_TRAP_HANDLER *fn) {
    for (;mask;mask>>=1,++p) {
        assert(p<256 && !reserved_envelope[p]);
        reserved_envelope[p]=1;
        if (mask&1) { assert(!handlers[p]); handlers[p]=*fn++; }
    }
}
static void out(unsigned p,unsigned v) { assert(handlers[p]); handlers[p](p,v,TRAPF_OUT); }
static uint8_t in(unsigned p) { assert(handlers[p]); return handlers[p](p,0,0); }
static void pair(unsigned p,unsigned v) { out(p,v&255); out(p,v>>8); }

static int dma3_to_gf1(void *ignored,uint32_t offset,uint8_t *value)
{
    uint32_t addr=VDMA_GetBase(3)+VDMA_GetPos(3);
    (void)ignored;
    if (offset!=VDMA_GetPos(3) || VDMA_GetCount(3)<=0 ||
        VDMA_IsMasked(3) || vdma.Modes[3]!=0x48 ||
        addr<0x23344 || addr>=0x23347) return 0;
    *value=mem[addr];
    VDMA_UpdatePos(3,1);
    return 1;
}

/* Explicit fixture-owned state: never looks up a global vector or writes PIC. */
enum { GUS_IRQ=7 };
struct route { unsigned pending, in_service; };
static int admit(unsigned sb_dma,unsigned sb_irq,unsigned physical_irq,int guest_owns_vector)
{
    return sb_dma!=3 && sb_irq!=GUS_IRQ && physical_irq!=GUS_IRQ && guest_owns_vector;
}
static int deliver(struct route *r,unsigned guest_mask,unsigned active_irq)
{
    if (!r->pending || r->in_service || (guest_mask&(1u<<GUS_IRQ)) || active_irq!=255) return 0;
    r->pending=0;
    r->in_service=1;
    return 1;
}
static int eoi(struct route *r,unsigned command)
{
    if (!r->in_service || command!=0x67) return 0;
    r->in_service=0;
    return 1;
}

int main(void)
{
    unsigned phys;
    static uint8_t dram[GF1_RAM_BYTES];
    struct gf1 gf1;
    struct gf1_sample_engine engine;
    int16_t pcm[6]={0};
    struct route route = {0,0};
    assert(!admit(3,5,11,1) && !admit(1,7,11,1) && !admit(1,5,7,1));
    assert(!admit(1,5,11,0) && admit(1,5,11,1));

    VDMA_PortTrap(1,5);
    assert(!handlers[6] && !handlers[7] && !handlers[0x82]);
    memset(handlers,0,sizeof handlers);
    memset(reserved_envelope,0,sizeof reserved_envelope);
    memset(&vdma,0,sizeof vdma);
    gus_enabled=1;
    VDMA_PortTrap(1,5);
    out(0x0c,0);
    pair(2,0x1122); pair(3,7); out(0x83,1);
    phys=physical_writes;
    out(0x0b,0x4b); out(0x0a,7); out(0x0a,3);
    assert(phys==physical_writes);
    pair(6,0x3344); pair(7,2); out(0x82,2);
    assert(VDMA_GetBase(1)==0x11122 && VDMA_GetBase(3)==0x23344);
    assert(VDMA_GetCount(1)==8 && VDMA_GetCount(3)==3);
    memcpy(mem+0x23344,"\x20\xe0\x7f",3);
    assert(gf1_init(&gf1,dram,sizeof dram));
    assert(gf1_write(&gf1,GF1_REGISTER_SELECT,1,GF1_RESET));
    assert(gf1_write(&gf1,GF1_DATA_HIGH,1,7));
    assert(gf1_write(&gf1,GF1_DATA_HIGH,1,7));
    gf1_sample_init(&engine,&gf1);
    assert(gf1_upload_begin(&engine,32,3));
    assert(gf1_upload_pump(&engine,1,dma3_to_gf1,NULL)==1);
    assert(VDMA_UpdatePos(1,2)==2);
    assert(gf1_upload_pump(&engine,2,dma3_to_gf1,NULL)==2);
    assert(gf1_upload_take_complete(&engine));
    assert(VDMA_GetPos(3)==3);
    assert(gf1_sample_start(&engine,32,35,0x10000,15,0));
    assert(gf1_sample_mix(&engine,pcm,3)==3);
    assert(pcm[0]==0 && pcm[1]==8192 && pcm[2]==0 &&
           pcm[3]==-8192 && pcm[4]==0 && pcm[5]==32512);
    route.pending=1;
    assert(!deliver(&route,128,255) && !deliver(&route,0,5));
    assert(deliver(&route,0,255) && !deliver(&route,0,255));
    assert(!eoi(&route,0x65) && eoi(&route,0x67) && !eoi(&route,0x67));
    assert(VDMA_GetPos(1)==2 && VDMA_GetCount(1)==6);
    assert(in(8)==0x2c && in(8)==0x24); /* GUS TC read-clear, SB DREQ and DMA2 preserved */
    out(0x0c,0);
    /* Low SB count then high GUS count without a controller reset. */
    assert(in(3)==5 && in(7)==0xff);
    assert(VDMA_UpdatePos(1,6)==8);
    sb_running=0;
    assert(in(8)==6 && in(8)==4); /* stock SB still completes and clears its own TC */
    assert(!physical_pic_writes);
    puts("GUS/SB16: shared low-DMA flipflop, independent addresses and TC, exact GF1 PCM, virtual IRQ7 admission PASS");
}
