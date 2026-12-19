/* SPDX-License-Identifier: GPL-2.0-only */
/* Disposable FreeDOS/QEMU probe. No software INT 0Dh or game assets. */
#include <dpmi.h>
#include <go32.h>
#include <sys/movedata.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

static volatile unsigned irq_count;
static void pm_irq5(void)
{
    /* Ack the 8-bit DSP latch, then send a specific master PIC EOI. */
    __asm__ volatile("inb %%dx,%%al" : : "d"(0x22e) : "eax", "memory");
    __asm__ volatile("outb %%al,%%dx" : : "a"(0x65), "d"(0x20) : "memory");
    ++irq_count;
}

static unsigned read_port(unsigned short port)
{
    unsigned char value;
    __asm__ volatile("inb %w1,%0" : "=a"(value) : "d"(port));
    return value;
}

static void write_port(unsigned short port, unsigned char value)
{
    __asm__ volatile("outb %0,%w1" : : "a"(value), "d"(port) : "memory");
}


/* Same ordinary GF1 PIO programming as the real-mode GF1PAIR control.
 * This client uses protected-mode port I/O and no private driver calls. */
static void gf1_write(unsigned char reg, unsigned short value)
{
    write_port(0x343, reg);
    __asm__ volatile("outw %0,%w1" : : "a"(value), "d"(0x344) : "memory");
}

static void gf1_wait(void)
{
    clock_t start = clock();
    while (clock() - start < CLOCKS_PER_SEC) {}
}

static int gf1_pio(int audible)
{
    gf1_write(0x4c, 0);
    gf1_write(0x4c, 0x100);
    gf1_write(0x4c, 0x300);
    gf1_write(0x0e, 31 << 8);
    for (unsigned i = 0; i < 192; ++i) {
        gf1_write(0x43, i);
        gf1_write(0x44, 0);
        write_port(0x347, i % 96 < 48 ? 32 : 224);
    }
    for (unsigned i = 0; i < 192; ++i) {
        gf1_write(0x43, i);
        gf1_write(0x44, 0);
        if (read_port(0x347) != (i % 96 < 48 ? 32u : 224u)) {
            puts("PMGF1: PIO sample readback failed"); return 1;
        }
    }
    write_port(0x342, 31);
    gf1_write(0x01, 0x09f2);
    gf1_write(0x02, 0);
    gf1_write(0x03, 0);
    gf1_write(0x04, 192 >> 7);
    gf1_write(0x05, (192u << 9) & 0xffff);
    gf1_write(0x0a, 0);
    gf1_write(0x0b, 0);
    gf1_write(0x0c, 0);
    gf1_write(0x09, 0xfff0);
    gf1_write(0x00, audible ? 0x0800 : 0x0300);
    gf1_wait();
    gf1_write(0x00, 0x0300);
    gf1_wait();
    puts(audible ? "PMGF1: protected PIO voice 31 PASS" : "PMGF1: protected PIO muted control PASS");
    return 0;
}


static volatile unsigned gf1_irq_count, gf1_irq_status;
static void pm_irq7(void)
{
    unsigned short status;
    __asm__ volatile("outb %%al,%%dx" : : "a"(0x41), "d"(0x343) : "memory");
    __asm__ volatile("inw %%dx,%%ax" : "=a"(status) : "d"(0x344) : "memory");
    gf1_irq_status = status;
    ++gf1_irq_count;
    __asm__ volatile("outb %%al,%%dx" : : "a"(0x67), "d"(0x20) : "memory");
}

static unsigned char gf1_pattern(unsigned i)
{
    return (unsigned char)(17u + i * 73u + (i >> 8) * 19u);
}

/* Scratch guest only: private conventional DOS allocation, ordinary DMA3
 * registers and an actual PM vector. No simulated interrupt or PIO upload. */
static int gf1_dma_irq(int dispatch)
{
    enum { MAX_SAMPLE = 8195 };
    static unsigned char src[MAX_SAMPLE];
    static const unsigned lengths[] = {192, 4097, MAX_SAMPLE};
    static const unsigned destinations[] = {0x200, 0x1000, 0x4000};
    int selector, result = 1;
    _go32_dpmi_seginfo original, hook, got;
    if (_go32_dpmi_lock_data((void *)&gf1_irq_count, sizeof(gf1_irq_count)) ||
        _go32_dpmi_lock_data((void *)&gf1_irq_status, sizeof(gf1_irq_status)) ||
        _go32_dpmi_lock_code((void *)pm_irq7, 128)) return 1;
    int segment = __dpmi_allocate_dos_memory((0x10000 + MAX_SAMPLE + 15) / 16,
                                            &selector);
    if (segment < 0) return 1;
    unsigned long address = (((unsigned long)segment << 4) + 0xfffful) & ~0xfffful;
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0f, &original);
    hook.pm_selector = _go32_my_cs();
    hook.pm_offset = (unsigned long)pm_irq7;
    if (_go32_dpmi_allocate_iret_wrapper(&hook)) {
        __dpmi_free_dos_memory(selector); return 1;
    }
    _go32_dpmi_set_protected_mode_interrupt_vector(0x0f, &hook);
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0f, &got);
    if (got.pm_selector != hook.pm_selector || got.pm_offset != hook.pm_offset)
        goto restore;
    gf1_write(0x4c, 0x0700);
    gf1_write(0x4c, 0x0700);
    unsigned cycles = dispatch == 2 ? 3 : 1;
    for (unsigned cycle = 0; cycle < cycles; ++cycle) {
      const unsigned dest = destinations[cycle], N = lengths[cycle];
      for (unsigned i = 0; i < N; ++i) src[i] = gf1_pattern(i + cycle * 13);
      dosmemput(src, N, address);
    for (unsigned i = 0; i < N + 2u; ++i) {
        gf1_write(0x43, dest - 1 + i);
        gf1_write(0x44, 0);
        write_port(0x347, 0xa5);
    }
    write_port(0x0a, 7);
    write_port(0x0c, 0);
    write_port(0x06, address & 255);
    write_port(0x06, (address >> 8) & 255);
    write_port(0x07, N - 1);
    write_port(0x07, (N - 1) >> 8);
    write_port(0x82, (address >> 16) & 255);
    write_port(0x0b, 0x4b);
    write_port(0x0a, 3);
    gf1_write(0x42, dest >> 4);
    if (dispatch == 1) write_port(0x33e, 0x71);
    clock_t posted = clock();
    gf1_write(0x41, 0x2100);
    if (dispatch) {
        /* Measure time to the real client interrupt, not the old fixed wait.
         * Only read the handler's counter here, not the emulated device. */
        while (gf1_irq_count < cycle + 1 &&
               clock() - posted < 3 * CLOCKS_PER_SEC) {}
        clock_t elapsed = clock() - posted;
        printf("PMGF1TIME: bytes=%u reached=%u elapsed_clocks=%lu clocks_per_sec=%lu\n",
               N, gf1_irq_count == cycle + 1, (unsigned long)elapsed,
               (unsigned long)CLOCKS_PER_SEC);
        gf1_wait(); /* Preserve the original check for duplicate delivery. */
    } else gf1_wait();
    write_port(0x0a, 7);
    unsigned seen = gf1_irq_count, status = gf1_irq_status, mismatches = 0;
    unsigned delivered = read_port(0x33e);
    write_port(0x343, 0x41);
    unsigned short pending;
    __asm__ volatile("inw %%dx,%%ax" : "=a"(pending) : "d"(0x344) : "memory");
    gf1_write(0x41, 0);
    for (unsigned i = 0; i < N + 2u; ++i) {
        gf1_write(0x43, dest - 1 + i);
        gf1_write(0x44, 0);
        unsigned expected = i == 0 || i == N + 1u ? 0xa5 : gf1_pattern(i - 1 + cycle * 13);
        if (read_port(0x347) != expected) ++mismatches;
    }
    unsigned tc = read_port(0x08) & 8;
    printf("PMGF1DMA: cycle=%u bytes=%u mismatches=%u irq7=%u status=%04x pending=%04x probe=%02x tc=%u\n",
           cycle + 1, N, mismatches, seen, status, (unsigned)pending, delivered, tc);
    if (mismatches || gf1_irq_count != seen ||
        (dispatch ? !(seen == cycle + 1 && (status & 0x4000) && delivered == 3 &&
                     !(pending & 0x4000)) :
                    !(seen == 0 && (pending & 0x4000) && delivered == 0)) ||
        (dispatch == 2 && !tc)) goto restore;
    }
    result = 0;
restore:
    _go32_dpmi_set_protected_mode_interrupt_vector(0x0f, &original);
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0f, &got);
    if (got.pm_selector != original.pm_selector || got.pm_offset != original.pm_offset) {
        puts("PMGF1DMA: protected vector restore refused"); fflush(stdout);
        for (;;) {}
    }
    _go32_dpmi_free_iret_wrapper(&hook);
    if (__dpmi_free_dos_memory(selector)) result = 1;
    if (!result) puts(dispatch ? "PMGF1DMA: cooperative protected IRQ7 PASS" :
                      "PMGF1DMA: bounded upload PASS; protected IRQ7 unarmed");
    if (!result && dispatch == 2) puts("PMGF1DMA: ordinary protected DMA and IRQ7 PASS");
    return result;
}

static int wait_dsp(unsigned short port, unsigned mask, unsigned want)
{
    clock_t start = clock();
    do {
        if ((read_port(port) & mask) == want) return 1;
    } while (clock() - start < CLOCKS_PER_SEC);
    return 0;
}

enum { SAMPLE_COUNT = 12288, DMA_ALIGN = 16384,
       HALF_COUNT = SAMPLE_COUNT / 2, REFILL_IRQS = 8 };
static unsigned char samples[SAMPLE_COUNT];

static int dsp_send(unsigned char command)
{
    if (!wait_dsp(0x22c, 0x80, 0)) return 0;
    write_port(0x22c, command);
    return 1;
}

static int start_dma(unsigned long address, int refill)
{
    unsigned block = (refill ? HALF_COUNT : SAMPLE_COUNT) - 1;
    const unsigned char commands[] = {
        0xd1, 0x41, 0x56, 0x22, /* speaker on, 22050 Hz */
        refill ? 0xc4 : 0xc0, 0x00, /* auto-init or single-cycle, unsigned mono */
        block & 0xff, block >> 8
    };
    write_port(0x0a, 5);
    write_port(0x0c, 0);
    write_port(0x02, address & 0xff);
    write_port(0x02, (address >> 8) & 0xff);
    write_port(0x83, (address >> 16) & 0xff);
    write_port(0x03, (SAMPLE_COUNT - 1) & 0xff);
    write_port(0x03, (SAMPLE_COUNT - 1) >> 8);
    write_port(0x0b, refill ? 0x59 : 0x49);
    write_port(0x0a, 1);
    for (unsigned i = 0; i < sizeof(commands); ++i)
        if (!dsp_send(commands[i])) return 0;
    return 1;
}

/* Refill only the completed half of the ring. Each pair of refills
 * changes pitch so stale DMA contents cannot pass the host WAV check. */
static int run_refills(unsigned long address)
{
    if (!start_dma(address, 1)) return 0;
    for (unsigned done = 1; done <= REFILL_IRQS; ++done) {
        clock_t start = clock();
        while (irq_count < done && clock() - start < 3 * CLOCKS_PER_SEC) {}
        if (irq_count != done) {
            printf("PMIRQ5: refill expected IRQ %u, got %u\n", done, irq_count);
            return 0;
        }
        if (done == REFILL_IRQS) return dsp_send(0xd0);
        unsigned period = done <= 2 ? 48 : done <= 4 ? 64 : 32;
        for (unsigned i = 0; i < HALF_COUNT; ++i)
            samples[i] = (i % period >= period / 2) ? 0xe0 : 0x20;
        dosmemput(samples, HALF_COUNT, address + ((done - 1) & 1u) * HALF_COUNT);
        if (irq_count != done) {
            printf("PMIRQ5: missed refill deadline at IRQ %u\n", done);
            return 0;
        }
    }
    return 0;
}

static void observe(unsigned wait_for_irq)
{
    clock_t start = clock();
    do {
        if (wait_for_irq && irq_count) break;
    } while (clock() - start < (wait_for_irq ? 3 : 1) * CLOCKS_PER_SEC);
}

int main(int argc, char **argv)
{
    _go32_dpmi_seginfo original, hook, got;
    unsigned baseline, after, settled;
    int quiet = argc == 2 && !strcmp(argv[1], "quiet");
    int refill = argc == 2 && !strcmp(argv[1], "refill");
    int dma = refill || (argc == 2 && !strcmp(argv[1], "dma"));
    int dma_selector, dma_segment = -1, dma_armed = 0, result = 1;
    unsigned long dma_address = 0;

    if (argc == 2 && !strcmp(argv[1], "gf1dma")) return gf1_dma_irq(0);
    if (argc == 2 && !strcmp(argv[1], "gf1irq")) return gf1_dma_irq(1);
    if (argc == 2 && !strcmp(argv[1], "gf1auto")) return gf1_dma_irq(2);
    if (argc == 2 && (!strcmp(argv[1], "gf1") || !strcmp(argv[1], "gf1mute")))
        return gf1_pio(!strcmp(argv[1], "gf1"));
    if (argc > 2 || (argc == 2 && !quiet && !dma)) return 2;
    if (_go32_dpmi_lock_data((void *)&irq_count, sizeof(irq_count)) ||
        _go32_dpmi_lock_code((void *)pm_irq5, 128)) {
        puts("PMIRQ5: memory lock refused"); return 1;
    }
    write_port(0x226, 1);
    for (unsigned i = 0; i < 16; ++i) (void)read_port(0x22e);
    write_port(0x226, 0);
    if (!wait_dsp(0x22e, 0x80, 0x80) || read_port(0x22a) != 0xaa) {
        puts("PMIRQ5: DSP reset refused"); return 1;
    }

    if (dma) {
        dma_segment = __dpmi_allocate_dos_memory((DMA_ALIGN + SAMPLE_COUNT) / 16,
                                                &dma_selector);
        if (dma_segment < 0) {
            puts("PMIRQ5: DOS sample allocation refused"); return 1;
        }
        dma_address = (((unsigned long)dma_segment << 4) + DMA_ALIGN - 1) &
                      ~(unsigned long)(DMA_ALIGN - 1);
        for (unsigned i = 0; i < SAMPLE_COUNT; ++i)
            samples[i] = (i & 16) ? 0xe0 : 0x20;
        dosmemput(samples, sizeof(samples), dma_address);
    }

    _go32_dpmi_get_protected_mode_interrupt_vector(0x0d, &original);
    hook.pm_selector = _go32_my_cs();
    hook.pm_offset = (unsigned long)pm_irq5;
    if (_go32_dpmi_allocate_iret_wrapper(&hook)) {
        puts("PMIRQ5: DPMI wrapper allocation refused");
        if (dma_segment >= 0) __dpmi_free_dos_memory(dma_selector);
        return 1;
    }
    _go32_dpmi_set_protected_mode_interrupt_vector(0x0d, &hook);
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0d, &got);
    if (got.pm_selector != hook.pm_selector || got.pm_offset != hook.pm_offset) {
        puts("PMIRQ5: protected vector readback mismatch"); goto restore;
    }
    printf("PMIRQ5: vector installed; mode=%s\n", refill ? "refill" : dma ? "dma" : quiet ? "quiet" : "F2");
    fflush(stdout);
    observe(0);
    baseline = irq_count;
    if (baseline) goto restore;
    if (dma) {
        dma_armed = 1;
        if (refill) {
            if (!run_refills(dma_address)) {
                puts("PMIRQ5: DMA refill failed"); goto restore;
            }
        } else {
            if (!start_dma(dma_address, 0)) {
                puts("PMIRQ5: DMA programming refused"); goto restore;
            }
            observe(1);
        }
    } else if (!quiet) {
        if (!dsp_send(0xf2)) goto restore;
        observe(1);
    }
    after = irq_count;
    observe(0);
    settled = irq_count;
    printf("PMIRQ5: before=%u after=%u settled=%u\n", baseline, after, settled);
    if (after == (unsigned)(refill ? REFILL_IRQS : !quiet) && settled == after) result = 0;

restore:
    if (dma_armed) {
        if (!dsp_send(0xd0)) result = 1;
        write_port(0x0a, 5);
    }
    _go32_dpmi_set_protected_mode_interrupt_vector(0x0d, &original);
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0d, &got);
    if (got.pm_selector != original.pm_selector || got.pm_offset != original.pm_offset) {
        puts("PMIRQ5: protected vector restore failed; stop scratch guest");
        fflush(stdout);
        for (;;) {}
    }
    _go32_dpmi_free_iret_wrapper(&hook);
    if (dma_segment >= 0 && __dpmi_free_dos_memory(dma_selector)) result = 1;
    if (!result) puts(refill ? "PMIRQ5: DMA refill IRQ5 PASS" :
                      dma ? "PMIRQ5: DMA IRQ5 PASS" :
                      quiet ? "PMIRQ5: quiet PASS" : "PMIRQ5: forced IRQ5 PASS");
    return result;
}
