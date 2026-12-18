/* SPDX-License-Identifier: GPL-2.0-only */
/* Disposable FreeDOS/QEMU probe. No DMA, software INT 0Dh, or game assets. */
#include <dpmi.h>
#include <go32.h>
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

static void observe(unsigned wait_for_irq)
{
    clock_t start = clock();
    do {
        if (wait_for_irq && irq_count) break;
    } while (clock() - start < CLOCKS_PER_SEC);
}

int main(int argc, char **argv)
{
    _go32_dpmi_seginfo original, hook, got;
    unsigned baseline, after, settled;
    int quiet = argc == 2 && !strcmp(argv[1], "quiet");
    int result = 1;

    if (argc > 2 || (argc == 2 && !quiet)) return 2;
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

    _go32_dpmi_get_protected_mode_interrupt_vector(0x0d, &original);
    hook.pm_selector = _go32_my_cs();
    hook.pm_offset = (unsigned long)pm_irq5;
    if (_go32_dpmi_allocate_iret_wrapper(&hook)) {
        puts("PMIRQ5: DPMI wrapper allocation refused"); return 1;
    }
    _go32_dpmi_set_protected_mode_interrupt_vector(0x0d, &hook);
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0d, &got);
    if (got.pm_selector != hook.pm_selector || got.pm_offset != hook.pm_offset) {
        puts("PMIRQ5: protected vector readback mismatch"); goto restore;
    }
    printf("PMIRQ5: vector installed; DSP F2=%s\n", quiet ? "off" : "on");
    fflush(stdout);
    observe(0);
    baseline = irq_count;
    if (baseline) goto restore;
    if (!quiet) {
        if (!wait_dsp(0x22c, 0x80, 0)) goto restore;
        write_port(0x22c, 0xf2); /* Generate one virtual IRQ without DMA. */
        observe(1);
    }
    after = irq_count;
    observe(0);
    settled = irq_count;
    printf("PMIRQ5: before=%u after=%u settled=%u\n", baseline, after, settled);
    if (after == !quiet && settled == after) result = 0;

restore:
    _go32_dpmi_set_protected_mode_interrupt_vector(0x0d, &original);
    _go32_dpmi_get_protected_mode_interrupt_vector(0x0d, &got);
    if (got.pm_selector != original.pm_selector || got.pm_offset != original.pm_offset) {
        puts("PMIRQ5: protected vector restore failed; stop scratch guest");
        fflush(stdout);
        for (;;) {}
    }
    _go32_dpmi_free_iret_wrapper(&hook);
    if (!result) puts(quiet ? "PMIRQ5: quiet PASS" : "PMIRQ5: forced IRQ5 PASS");
    return result;
}
