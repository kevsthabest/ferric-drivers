/* SPDX-License-Identifier: GPL-2.0-only
 * VSBHDA memory-only proof. No device I/O, DMA grant, or IRQ hook. */
#ifndef FERRIC_XMS_PROBE_H
#define FERRIC_XMS_PROBE_H

enum { FXMS_KIB = 4, FXMS_BYTES = FXMS_KIB * 1024 };
struct ferric_xms_entry { uint16_t segment, offset; };

static int ferric_xms_entry(struct ferric_xms_entry *entry)
{
    __dpmi_regs r = {0}, e = {0};
    r.x.ax = 0x4300;
    e.x.ax = 0x4310;
    if (__dpmi_simulate_real_mode_interrupt(0x2f, &r) || r.h.al != 0x80 ||
        __dpmi_simulate_real_mode_interrupt(0x2f, &e) || !e.x.es)
        return 0;
    entry->segment = e.x.es;
    entry->offset = e.x.bx;
    return 1;
}

static int ferric_xms_call(const struct ferric_xms_entry *entry,
                           uint16_t op, uint16_t arg, __dpmi_regs *out)
{
    __dpmi_regs r = {0};
    r.x.cs = entry->segment;
    r.x.ip = entry->offset;
    r.x.ax = op;
    r.x.dx = arg;
    if (__dpmi_simulate_real_mode_procedure_retf(&r) || r.x.ax != 1)
        return 0;
    if (out)
        *out = r;
    return 1;
}
static int ferric_xms_info(const struct ferric_xms_entry *entry,
                           uint16_t handle, unsigned locks, unsigned kib)
{
    __dpmi_regs r;
    return ferric_xms_call(entry, 0x0e00, handle, &r) &&
        r.h.bh == locks && r.x.dx == kib;
}

enum ferric_xms_state { FXMS_EMPTY, FXMS_PINNED, FXMS_RETAINED };
struct ferric_xms_ring {
    struct ferric_xms_entry xms;
    __dpmi_meminfo map;
    uint16_t handle, kib;
    uint32_t physical;
    enum ferric_xms_state state;
};

static int ferric_xms_release_lock(struct ferric_xms_ring *ring)
{
    if (!ferric_xms_info(&ring->xms, ring->handle, 1, ring->kib) ||
        !ferric_xms_call(&ring->xms, 0x0d00, ring->handle, 0) ||
        !ferric_xms_info(&ring->xms, ring->handle, 0, ring->kib))
        return 10;
    if (!ferric_xms_call(&ring->xms, 0x0a00, ring->handle, 0))
        return 11;
    ring->handle = ring->kib = 0;
    ring->physical = 0;
    ring->map.address = 0;
    ring->state = FXMS_EMPTY;
    return 0;
}

/* Call only while the loader can prove that the device was never armed. */
static int ferric_xms_unpin(struct ferric_xms_ring *ring)
{
    if (ring->state != FXMS_PINNED)
        return 12;
    ring->state = FXMS_RETAINED;
    if (__dpmi_free_physical_address_mapping(&ring->map))
        return 9;
    return ferric_xms_release_lock(ring);
}

static int ferric_xms_pin_size_report(struct ferric_xms_ring *ring, unsigned kib,
                                      unsigned map_bytes,
                                      void (*mark)(unsigned, const char *),
                                      unsigned slot)
{
    __dpmi_regs r;
    if (ring->state != FXMS_EMPTY || !kib || kib > 24U * 1024U ||
        !map_bytes || map_bytes > kib * 1024UL || (map_bytes & 4095U))
        return 12;
    if (!ferric_xms_entry(&ring->xms))
        return 1;
    ring->state = FXMS_RETAINED;
    ring->kib = (uint16_t)kib;
    if (!ferric_xms_call(&ring->xms, 0x0900, ring->kib, &r) || !r.x.dx)
        return 2;
    ring->handle = r.x.dx;
    if (!ferric_xms_info(&ring->xms, ring->handle, 0, ring->kib))
        return 3;
    if (!ferric_xms_call(&ring->xms, 0x0c00, ring->handle, &r))
        return 4;
    ring->physical = ((uint32_t)r.x.dx << 16) | r.x.bx;
    if (!ferric_xms_info(&ring->xms, ring->handle, 1, ring->kib))
        return 5;
    if (ring->physical < 0x100000UL || (ring->physical & 1023U) ||
        ring->physical > 0x3fffffffUL - (ring->kib * 1024UL - 1U)) {
        int result = ferric_xms_release_lock(ring);
        return result ? result : 6;
    }
    ring->map.address = ring->physical;
    /* The ALi DMA range is the full locked allocation. Only the CPU
     * prefix consumes HDPMI page tables. Preserve this size for unmap. */
    ring->map.size = map_bytes;
    /* Do not guess whether an unconfirmed mapping or lock is still live. */
    if (mark)
        mark(slot, "map-enter");
    if (__dpmi_physical_address_mapping(&ring->map))
        return 7;
    if (mark)
        mark(slot, "map-return");
    ring->state = FXMS_PINNED;
    if (!ring->map.address || ring->map.address > 0xffffffffUL - (map_bytes - 1U) ||
        (ring->map.address & 3U)) {
        int result = ferric_xms_unpin(ring);
        return result ? result : 8;
    }
    return 0;
}

static int ferric_xms_pin_size(struct ferric_xms_ring *ring, unsigned kib)
{
    return ferric_xms_pin_size_report(ring, kib, kib * 1024UL, 0, 0);
}

static int ferric_xms_pin(struct ferric_xms_ring *ring)
{
    return ferric_xms_pin_size(ring, FXMS_KIB);
}

static int ferric_xms_probe(void)
{
    struct ferric_xms_ring ring = {0};
    volatile uint32_t *words;
    int result = ferric_xms_pin(&ring), cleanup;
    if (result)
        return result;
    words = NearPtr(ring.map.address);
    words[0] = 0x514f4f4cUL;
    words[FXMS_BYTES / 4 - 1] = 0x5a31f7e2UL;
    if (words[0] != 0x514f4f4cUL ||
        words[FXMS_BYTES / 4 - 1] != 0x5a31f7e2UL)
        result = 8;
    words[0] = 0;
    words[FXMS_BYTES / 4 - 1] = 0;
    cleanup = ferric_xms_unpin(&ring);
    return cleanup ? cleanup : result;
}
#endif
