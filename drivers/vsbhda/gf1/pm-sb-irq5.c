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

static int wait_dsp(unsigned short port, unsigned mask, unsigned want)
{
    clock_t start = clock();
    do {
        if ((read_port(port) & mask) == want) return 1;
    } while (clock() - start < CLOCKS_PER_SEC);
    return 0;
}

enum { SAMPLE_COUNT = 12288, DMA_ALIGN = 16384 };
static unsigned char samples[SAMPLE_COUNT];

static int dsp_send(unsigned char command)
{
    if (!wait_dsp(0x22c, 0x80, 0)) return 0;
    write_port(0x22c, command);
    return 1;
}

static int start_dma(unsigned long address)
{
    static const unsigned char commands[] = {
        0xd1, 0x41, 0x56, 0x22, /* speaker on, 22050 Hz */
        0xc0, 0x00,             /* single-cycle, unsigned mono 8-bit SB16 */
        (SAMPLE_COUNT - 1) & 0xff, (SAMPLE_COUNT - 1) >> 8
    };
    write_port(0x0a, 5);
    write_port(0x0c, 0);
    write_port(0x02, address & 0xff);
    write_port(0x02, (address >> 8) & 0xff);
    write_port(0x83, (address >> 16) & 0xff);
    write_port(0x03, (SAMPLE_COUNT - 1) & 0xff);
    write_port(0x03, (SAMPLE_COUNT - 1) >> 8);
    write_port(0x0b, 0x49);
    write_port(0x0a, 1);
    for (unsigned i = 0; i < sizeof(commands); ++i)
        if (!dsp_send(commands[i])) return 0;
    return 1;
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
    int dma = argc == 2 && !strcmp(argv[1], "dma");
    int dma_selector, dma_segment = -1, dma_armed = 0, result = 1;
    unsigned long dma_address = 0;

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
    printf("PMIRQ5: vector installed; mode=%s\n", dma ? "dma" : quiet ? "quiet" : "F2");
    fflush(stdout);
    observe(0);
    baseline = irq_count;
    if (baseline) goto restore;
    if (dma) {
        dma_armed = 1;
        if (!start_dma(dma_address)) {
            puts("PMIRQ5: DMA programming refused"); goto restore;
        }
        observe(1);
    } else if (!quiet) {
        if (!dsp_send(0xf2)) goto restore;
        observe(1);
    }
    after = irq_count;
    observe(0);
    settled = irq_count;
    printf("PMIRQ5: before=%u after=%u settled=%u\n", baseline, after, settled);
    if (after == !quiet && settled == after) result = 0;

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
    if (!result) puts(dma ? "PMIRQ5: DMA IRQ5 PASS" :
                      quiet ? "PMIRQ5: quiet PASS" : "PMIRQ5: forced IRQ5 PASS");
    return result;
}
