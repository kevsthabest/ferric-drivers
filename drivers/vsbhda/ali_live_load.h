/* SPDX-License-Identifier: GPL-2.0-only
 * Foreground loader. No file or XMS calls in the resident mixer/IRQ.
 * A single-tasking DOS prompt uses the existing emulated mixer mailbox. */
#include <conio.h>
static uint32_t ferric_dos_paragraph(int *selector);
#pragma aux ferric_dos_paragraph = \
    "xor edx,edx" "mov bx,1" "mov ax,100h" "int 31h" \
    "jnc short okay" "xor eax,eax" "xor edx,edx" "okay:" \
    "mov [ecx],dx" "movzx eax,ax" "shl eax,4" \
    parm [ecx] modify exact [bx dx eax]

static unsigned ferric_mail_read(unsigned index)
{
    outp(0x224, index);
    return inp(0x225) & 255U;
}
static void ferric_mail_write(unsigned index, unsigned value)
{
    outp(0x224, index);
    outp(0x225, value);
}
static void ferric_mail_op(unsigned op)
{
    ferric_mail_write(0xcc,0x46);
    ferric_mail_write(0xcd,0x42);
    ferric_mail_write(0xd5,op);
}
static int ferric_xms_copy(const struct ferric_xms_ring *src,
                            unsigned target, unsigned bytes)
{
    __dpmi_regs r = {0};
    int sel = 0, ok;
    uint32_t p;
    if (!bytes || (bytes & 1U) || bytes > ferric_bank_limit ||
        target == src->handle ||
        !ferric_xms_info(&src->xms, src->handle, 1, src->kib) ||
        !ferric_xms_info(&src->xms, (uint16_t)target, 1, FERRIC_LIVE_KIB))
        return 0;
    p = ferric_dos_paragraph(&sel);
    if (!p || !sel)
        return 0;
    WriteLinearD(p, bytes);
    WriteLinearW(p + 4, src->handle);
    WriteLinearD(p + 6, 0);
    WriteLinearW(p + 10, (uint16_t)target);
    WriteLinearD(p + 12, 0);
    r.x.cs = src->xms.segment;
    r.x.ip = src->xms.offset;
    r.x.ax = 0x0b00; /* XMS Move */
    r.x.ds = (uint16_t)(p >> 4);
    r.x.si = (uint16_t)(p & 15U);
    ok = !__dpmi_simulate_real_mode_procedure_retf(&r) && r.x.ax == 1;
    if (__dpmi_free_dos_memory(sel))
        ok = 0;
    return ok;
}

static int ferric_foreground_bank(const char *path)
{
    unsigned slot, handle, i, status, old, capacity;
    int leased = 0, ok = 0;
    if (ferric_mail_read(0xc8) != 'F' || ferric_mail_read(0xc9) != 'B' ||
        ferric_mail_read(0xca) != 1 || ferric_mail_read(0xd0) != 'L') {
        printf("ALIFONT: start the matching VSBHDA with /FALIVE first\n");
        goto done;
    }
    capacity = ferric_mail_read(0xda);
    if (capacity != ASB_DEFAULT_MIB && capacity != ASB_LARGE_MIB) {
        printf("ALIFONT: use the loader bundled with the resident driver\n");
        goto done;
    }
    ferric_bank_limit = (uint32_t)capacity << 20;
    old = ferric_mail_read(0xcb);
    if ((old != 1 && old != 2) || ferric_mail_read(0xd1)) {
        printf("ALIFONT: another request is pending or hardware MIDI is held\n");
        goto done;
    }
    if (!ferric_load_bank(path,1,&ferric_bank_data,&ferric_bank_bytes)) {
        printf("ALIFONT: could not prepare SF2; active bank unchanged\n");
        goto done;
    }

    ferric_mail_op(1);
    slot = ferric_mail_read(0xd1);
    if (slot != 3U - old)
        goto done;
    leased = 1;
    handle = ferric_mail_read(0xd2);
    handle |= ferric_mail_read(0xd3) << 8;
    if (!handle || !ferric_xms_copy(&ferric_note_ring, handle, ferric_bank_bytes)) {
        printf("ALIFONT: transfer failed; active bank unchanged\n");
        goto done;
    }
    for (i=0; i<4; ++i)
        ferric_mail_write(0xd6+i,(ferric_bank_bytes >> (8*i)) & 255U);
    ferric_mail_op(2);
    /* Only the IRQ changes the active pointer; never free resident memory. */
    leased = 0;
    for (i=0; i<65536UL; ++i) {
        status = ferric_mail_read(0xcb);
        if (status == slot) {
            printf("ALIFONT: active slot %u\n",slot);
            ok = 1;
            goto done;
        }
        if (status != 0x80) break;
    }
    printf("ALIFONT: switch not confirmed; check ALIBANK status before starting a game\n");
done:
    if (leased) ferric_mail_op(3);
    outp(0x224,0x22);
    if (ferric_note_ring.state == FXMS_PINNED)
        (void)ferric_xms_unpin(&ferric_note_ring);
    if (ferric_note_ring.state == FXMS_RETAINED) {
        printf("ALIFONT: temporary XMS retained; cold power-off recommended\n");
        ok = 0;
    }
    return ok ? 0 : 1;
}

/* Exercise the same real-mode XMS Move without a card or mixer mailbox. */
static int ferric_live_copy_probe(const char *path)
{
    int ok = 0;
    if (ferric_load_bank(path,1,&ferric_bank_data,&ferric_bank_bytes) &&
        !ferric_xms_pin_size_report(&ferric_alt_ring, ferric_bank_limit / 1024U, FXMS_GAP_KIB, 0, 0) &&
        ferric_bank_disjoint(&ferric_alt_ring,&ferric_note_ring) &&
        ferric_xms_copy(&ferric_note_ring,ferric_alt_ring.handle,ferric_bank_bytes)) {
        const uint8_t *copy = NearPtr(ferric_alt_ring.map.address);
        ok = asb_validate(copy,ferric_bank_bytes) &&
             !memcmp(copy,ferric_bank_data,ferric_bank_bytes);
    }
    if (ferric_alt_ring.state == FXMS_PINNED && ferric_xms_unpin(&ferric_alt_ring))
        ok = 0;
    if (ferric_note_ring.state == FXMS_PINNED && ferric_xms_unpin(&ferric_note_ring))
        ok = 0;
    printf("ALIFONT: XMS copy %s\n", ok ? "PASS" : "refused");
    return ok ? 0 : 1;
}

/* Mirror /FALIVE's allocation order in a fresh DOS client, with no audio
 * provider or device initialized. Keep all three windows live while sampling. */
static int ferric_live_pair_probe(const char *path, int retain)
{
    volatile uint8_t *first, *second;
    unsigned offset;
    int ok = 0;
    ferric_live_requested = 1;
    if (ferric_pin_pcm())
        goto done;
    memset(NearPtr(ferric_ali_ring.map.address), 0, FXMS_BYTES);
    ferric_live_mark(1, "load-enter");
    if (!ferric_load_bank(path,1,&ferric_bank_data,&ferric_bank_bytes))
        goto done;
    ferric_live_mark(1, "load-return");
    ferric_loading_bank = &ferric_alt_ring;
    second = ferric_alloc_bank(ASB_HEADER);
    ferric_loading_bank = &ferric_note_ring;
    if (!second || ferric_note_ring.map.size != ferric_bank_limit ||
        ferric_alt_ring.map.size != ferric_bank_limit ||
        ferric_note_ring.kib != FERRIC_LIVE_KIB || ferric_alt_ring.kib != FERRIC_LIVE_KIB)
        goto done;

    first = NearPtr(ferric_note_ring.map.address);
    ferric_live_mark(1, "read-enter");
    if (!asb_validate((const uint8_t *)first,ferric_bank_bytes))
        goto done;
    /* Read an edge byte from every page, including pages unused by the bank. */
    for (offset = 4095U; offset < ferric_bank_limit; offset += 4096U)
        (void)first[offset];
    ferric_live_mark(1, "read-return");

    ferric_live_mark(2, "read-enter");
    for (offset = 4095U; offset < ferric_bank_limit; offset += 4096U)
        (void)second[offset];
    ferric_live_mark(2, "read-return");

    /* Only the disposable probe copies an entire slot, not production ALIFONT. */
    first[ferric_bank_limit - 1] = 0x5a;
    second[ferric_bank_limit - 1] = 0xa5;
    if (ferric_xms_copy(&ferric_note_ring,ferric_alt_ring.handle,ferric_bank_limit) &&
        first[ferric_bank_limit - 1] == 0x5a && second[ferric_bank_limit - 1] == 0x5a &&
        asb_validate((const uint8_t *)second,ferric_bank_bytes) &&
        !memcmp((const uint8_t *)first,(const uint8_t *)second,ferric_bank_bytes))
        ok = 1;
done:
    if (ok && retain)
        return 0; /* disposable VM build enters the upstream TSR tail */
    if (ferric_alt_ring.state == FXMS_PINNED && ferric_xms_unpin(&ferric_alt_ring))
        ok = 0;
    if (ferric_note_ring.state == FXMS_PINNED && ferric_xms_unpin(&ferric_note_ring))
        ok = 0;
    if (ferric_ali_ring.state == FXMS_PINNED && ferric_xms_unpin(&ferric_ali_ring))
        ok = 0;
    printf("ALIPAIR: two-window startup %s\n", ok ? "PASS" : "refused");
    return ok ? 0 : 1;
}
