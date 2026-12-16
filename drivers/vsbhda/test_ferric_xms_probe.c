/* SPDX-License-Identifier: GPL-2.0-only */
#include <assert.h>
#include <stdint.h>
#include <stddef.h>
/* Only the semantic fields consumed by the probe; firmware layout is tested
 * by compiling and running the real VSBHDA launcher under DOS. */
typedef struct {
    struct { uint16_t ax, bx, dx, es, cs, ip; } x;
    struct { uint8_t al, bh; } h;
} __dpmi_regs;
typedef struct { uint32_t handle, size, address; } __dpmi_meminfo;
static int __dpmi_simulate_real_mode_interrupt(int, __dpmi_regs *);
static int __dpmi_simulate_real_mode_procedure_retf(__dpmi_regs *);
static int __dpmi_physical_address_mapping(__dpmi_meminfo *);
static int __dpmi_free_physical_address_mapping(__dpmi_meminfo *);
static unsigned fail_at, calls, locks, allocated, mapped, flags;
static unsigned expected_kib = 4, expected_span = 4096;
static uint32_t data[1024];
static void *NearPtr(uint32_t p) { assert(p==0x300000); return data; }
#include "ferric_xms_probe.h"
static int __dpmi_simulate_real_mode_interrupt(int vector, __dpmi_regs *r) {
    assert(vector==0x2f);
    if (++calls==fail_at) return -1;
    if (r->x.ax==0x4300) r->h.al=0x80;
    else { assert(r->x.ax==0x4310); r->x.es=0x1000; r->x.bx=0x1234; }
    return 0;
}
static int __dpmi_simulate_real_mode_procedure_retf(__dpmi_regs *r) {
    unsigned cmd=r->x.ax;
    assert(r->x.cs==0x1000 && r->x.ip==0x1234);
    if (++calls==fail_at) return -1;
    r->x.ax=1;
    if (cmd==0x0900) {
        assert(!allocated && r->x.dx==expected_kib); allocated=1; r->x.dx=79;
    } else {
        assert(allocated && r->x.dx==79);
        switch(cmd) {
        case 0x0e00:
            r->h.bh=locks; r->x.dx=expected_kib; break;
        case 0x0c00:
            assert(!locks); locks=1;
            r->x.dx=(flags==1 ? 0x4000 : 0x20); r->x.bx=0; break;
        case 0x0d00:
            assert(locks==1 && !mapped); locks=0; break;
        case 0x0a00:
            assert(!locks && !mapped); allocated=0; break;
        default: assert(0);
        }
    }
    return 0;
}
static int __dpmi_physical_address_mapping(__dpmi_meminfo *m) {
    assert(m->address==0x200000 && m->size==expected_span && locks==1 && !mapped);
    if (++calls==fail_at) return -1;
    mapped=1; m->address=flags==2 ? 0 : 0x300000; return 0;
}
static int __dpmi_free_physical_address_mapping(__dpmi_meminfo *m) {
    assert(m->address==(flags==2 ? 0 : 0x300000) && m->size==expected_span && locks==1 && mapped);
    assert(!data[0] && !data[1023]);
    if (++calls==fail_at) return -1;
    mapped=0; return 0;
}
int main(void){
    unsigned i; const int rc[12]={1,1,2,3,4,5,7,9,10,10,10,11};
    assert(!ferric_xms_probe() && calls==12 && !allocated && !mapped && !locks);
    for (i=1;i<=12;i++) {
       fail_at=i; calls=locks=allocated=mapped=0;
       assert(ferric_xms_probe()==rc[i-1] && calls==i);
    }
    fail_at=calls=locks=allocated=mapped=0; flags=1;
    assert(ferric_xms_probe()==6 && !allocated && !mapped && !locks);
    flags=2;
    assert(ferric_xms_probe()==8 && !allocated && !mapped && !locks);
    {
        struct ferric_xms_ring ring = {0};
        flags = calls = 0;
        assert(!ferric_xms_pin(&ring) && ring.state == FXMS_PINNED &&
               ring.handle == 79 && ring.physical == 0x200000 && calls == 7);
        assert(ferric_xms_pin(&ring) == 12 && calls == 7);
        assert(!ferric_xms_unpin(&ring) && ring.state == FXMS_EMPTY &&
               !ring.handle && !ring.physical && calls == 12);
        assert(ferric_xms_unpin(&ring) == 12 && calls == 12);
        expected_kib = 24576 + 4;
        expected_span = 24U * 1024 * 1024;
        assert(ferric_xms_pin_size_report(&ring, 4, 8192, NULL, 0) == 12);
        assert(ferric_xms_pin_size_report(&ring, 5, 4, NULL, 0) == 12);
        assert(ferric_xms_pin_size_report(&ring, 4, 4095, NULL, 0) == 12);
        assert(calls == 12);
        assert(!ferric_xms_pin_size_report(&ring, 24576, FXMS_GAP_KIB, NULL, 0));
        assert(ring.kib == expected_kib && ring.map.size == expected_span);
        assert(!ferric_xms_unpin(&ring) && !allocated && !mapped && !locks);
    }
    return 0;
}
