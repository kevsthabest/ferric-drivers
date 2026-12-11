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
                           uint16_t handle, unsigned locks)
{
    __dpmi_regs r;
    return ferric_xms_call(entry, 0x0e00, handle, &r) &&
        r.h.bh == locks && r.x.dx == FXMS_KIB;
}

static int ferric_xms_probe(void)
{
    struct ferric_xms_entry xms;
    __dpmi_regs r;
    __dpmi_meminfo map = {0};
    uint16_t handle;
    uint32_t physical;
    volatile uint32_t *words;
    int result;
    if (!ferric_xms_entry(&xms))
        return 1;
    if (!ferric_xms_call(&xms, 0x0900, FXMS_KIB, &r) || !r.x.dx)
        return 2;
    handle = r.x.dx;
    if (!ferric_xms_info(&xms, handle, 0))
        return 3; /* Identity/lock ownership not established. */
    if (!ferric_xms_call(&xms, 0x0c00, handle, &r))
        return 4; /* Ambiguous lock completion: never guess state. */
    physical = ((uint32_t)r.x.dx << 16) | r.x.bx;
    if (!ferric_xms_info(&xms, handle, 1))
        return 5;
    result = 6;
    if (physical < 0x100000UL || (physical & 1023U) ||
        physical > 0x3fffffffUL - (FXMS_BYTES - 1U))
        goto unlock;
    map.address = physical;
    map.size = FXMS_BYTES;
    /* If the host does not confirm completion, do not unlock a potentially
       mapped block; no DMA can have been armed by this diagnostic. */
    if (__dpmi_physical_address_mapping(&map))
        return 7;
    result = 8;
    if (map.address && map.address <= 0xffffffffUL - (FXMS_BYTES - 1U) &&
        !(map.address & 3U)) {
        words = NearPtr(map.address);
        words[0] = 0x514f4f4cUL;
        words[FXMS_BYTES / 4 - 1] = 0x5a31f7e2UL;
        if (words[0] == 0x514f4f4cUL &&
            words[FXMS_BYTES / 4 - 1] == 0x5a31f7e2UL)
            result = 0;
        words[0] = 0;
        words[FXMS_BYTES / 4 - 1] = 0;
    }
    if (__dpmi_free_physical_address_mapping(&map))
        return 9;
unlock:
    if (!ferric_xms_info(&xms, handle, 1) ||
        !ferric_xms_call(&xms, 0x0d00, handle, 0) ||
        !ferric_xms_info(&xms, handle, 0))
        return 10;
    if (!ferric_xms_call(&xms, 0x0a00, handle, 0))
        return 11;
    return result;
}
#endif
