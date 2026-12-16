/* SPDX-License-Identifier: GPL-2.0-only */
/* Included only in the disposable MPUIRQ executable, after the upstream
 * Watcom DPMI/linear-memory declarations and PSP/stack helpers. */
#include "mpu401/split_witness.h"
#include "mpu401/intelligent.c"
#include "mpu401/guest_bus.c"
#include "mpu401/irqblob.h"

/* STACKISR's sound IRQ installation normally records SS here. This
 * audio-free fixture calls the same stack switchers without that install. */
extern uint32_t dwDS;
static unsigned probe_stack_selector(void);
#pragma aux probe_stack_selector = \
    "xor eax,eax" "mov ax,ss" value [eax] modify exact [eax]

static struct mpu401_bus probe_bus;
static unsigned probe_in, probe_out, probe_note;
static unsigned probe_ticks, probe_delivery, probe_closed, probe_async_error;
static uint8_t probe_pcm[3];
static volatile uint8_t *probe_live;
static uint8_t probe_query, probe_armed;
static int probe_resident, probe_music, probe_standard, probe_pic, probe_masks, probe_clock, probe_period, probe_split;
unsigned Ferric_StreamMode;
static unsigned probe_stream_refuse, probe_stream_retries, probe_stream_live;
static unsigned probe_stream_off, probe_live_refills;
static volatile unsigned probe_stream_lock;
static unsigned probe_trylock(volatile unsigned *);
#pragma aux probe_trylock = "mov eax,1" "xchg eax,[edx]" \
    parm [edx] value [eax] modify exact [eax]
volatile unsigned Ferric_SplitState; /* 0 off, 1 arm, 2 run, 3 done, 4 fault */
static uint32_t probe_split_tick, probe_split_pos, probe_split_count;
static void *probe_ich;
static uint32_t probe_ich_tick, probe_ich_pos, probe_ich_count;
static uint8_t probe_ich_started, probe_ich_reply;
extern int Ferric_ICH_Check(void *);
extern uint32_t Ferric_ICH_Read(void *,unsigned);
static int probe_ich_attach(void *aui)
{
    if (!Ferric_ICH_Check(aui)) return 0;
    probe_ich = aui;
    return 1;
}
static uint32_t probe_ich_read(unsigned index)
{
    return Ferric_ICH_Read(probe_ich,index);
}
int Ferric_SplitPermit(void)
{
    volatile const uint32_t *clock = NearPtr(0x46c);
    uint32_t tick, pos, count;
    if (!probe_split || !probe_ich || Ferric_SplitState<1 || Ferric_SplitState>2) return 0;
    tick = *clock;
    count = probe_ich_read(0xfff1);
    pos = probe_ich_read(0xfff0);
    if (pos>=65536UL || (pos&3) || tick!=*clock || count!=probe_ich_read(0xfff1))
        goto fail;
    if (Ferric_SplitState==1) {
        probe_split_tick = tick;
        probe_split_pos = pos;
        probe_split_count = count;
        Ferric_SplitState = 2;
        return 0;
    }
    if (!ferric_split_forward(probe_split_tick,probe_split_pos,probe_split_count,tick,pos,count))
        goto fail;
    probe_split_tick = tick;
    probe_split_pos = pos;
    probe_split_count = count;
    return 1;
fail:
    Ferric_SplitState = 4;
    return 0;
}
void Ferric_StreamTick(void)
{
    if (Ferric_StreamMode && Ferric_SplitState==2) {
        if (probe_stream_live && probe_trylock(&probe_stream_lock)) {
            Ferric_SplitState = 4;
            return;
        }
        (void)mpu401_bus_advance_us(&probe_bus,5000);
        if (probe_stream_live) probe_stream_lock = 0;
    }
}
int Ferric_StreamFinish(void)
{
    return probe_note==2 && probe_stream_retries==probe_stream_refuse &&
        (!probe_stream_live || (probe_stream_off==2 && probe_live_refills==2));
}
static void probe_ich_observe(unsigned finish)
{
    volatile const uint32_t *clock = NearPtr(0x46c);
    uint32_t tick = *clock, count = probe_ich_read(0xfff1);
    uint32_t pos = probe_ich_read(0xfff0), after = probe_ich_read(0xfff1);
    uint32_t elapsed, delta, descriptors;
    probe_ich_reply = 0;
    if (tick!=*clock || count!=after || pos>=65536UL || (pos&3)) {
        probe_ich_started = 0;
        return;
    }
    if (!finish) {
        probe_ich_tick = tick;
        probe_ich_pos = pos;
        probe_ich_count = count;
        probe_ich_started = 1;
        probe_ich_reply = 0xa6;
        return;
    }
    if (!probe_ich_started) return;
    probe_ich_started = 0;
    elapsed = tick-probe_ich_tick;
    /* Three BIOS ticks span between two and four periods of 54.925ms,
     * strictly below one lap of 32 hardware descriptors at 10.667ms. */
    if (elapsed!=3 || count<=probe_ich_count) return;
    delta = (pos-probe_ich_pos)&65535UL;
    descriptors = ((probe_ich_pos&2047U)+delta)/2048U;
    if (delta<18000UL || delta>45000UL || count-probe_ich_count>descriptors+1) return;
    probe_ich_reply = 0x5b;
}
static uint8_t probe_shadow[2], probe_physical[2];
static unsigned probe_blocked_master, probe_blocked_slave;

/* Trap owner keeps existing behavior for every other IMR bit, including
 * the audio driver's forced unmask of its own hardware interrupt. */
uint8_t Ferric_MPU_MaskWrite(uint16_t port,uint8_t guest,uint8_t cooked)
{
    unsigned slave = port==0xa1, bit = slave ? 2 : 4;
    if (!probe_masks) return cooked;
    probe_shadow[slave] = guest & bit;
    return (cooked & ~bit) | (UntrappedIO_IN(port) & bit);
}
uint8_t Ferric_MPU_MaskRead(uint16_t port,uint8_t cooked)
{
    unsigned slave = port==0xa1, bit = slave ? 2 : 4;
    return probe_masks ? ((cooked & ~bit) | probe_shadow[slave]) : cooked;
}
static unsigned probe_pic_stage, probe_pic_dispatch, probe_pic_registered;
void Ferric_MPU_PICReady(int ready) { probe_pic_registered = ready != 0; }
int Ferric_MPU_PICEnabled(void) { return probe_pic; }

/* Only consume the exact, specific protected transaction. The physical
 * timer is in service underneath; its EOI must remain with the BIOS. */
int Ferric_MPU_PicWrite(uint16_t port,uint8_t value)
{
    unsigned next = 0;
    if (!probe_pic_dispatch) return 0;
    if ((port==0xa0 && value==0x61) || (port==0x20 && value==0x62)) {
        if (port==0xa0 && probe_pic_stage==0 && !(PIC_GetISR(1)&2) &&
            mpu401_bus_eoi(&probe_bus,MPU401_EOI_SLAVE)) next = 1;
        if (port==0x20 && probe_pic_stage==1 && !(PIC_GetISR(0)&4) &&
            mpu401_bus_eoi(&probe_bus,MPU401_EOI_MASTER)) next = 2;
        if (next) probe_pic_stage = next;
        else probe_async_error = 1;
        return 1; /* do not pass a disputed synthetic transaction to hardware */
    }
    if ((port==0xa0 || port==0x20) && value==0x20) {
        /* Unsupported topology: refuse nonspecific EOI during the diagnostic. */
        probe_async_error = 1;
        return 1;
    }
    return 0;
}
extern int Ferric_MPUQueueEvent(const uint8_t *, unsigned);

/* Use DPMI vector services rather than assuming the host reads the IVT
 * directly. The test VM has no MPU or sound card. */
static int probe_vector_get(__dpmi_raddr *, unsigned);
#pragma aux probe_vector_get = \
    "mov ax,0200h" "int 31h" \
    "mov [esi],dx" "mov [esi+2],cx" "sbb eax,eax" \
    parm [esi] [ebx] value [eax] modify exact [eax ebx ecx edx]

static int probe_vector_set(const __dpmi_raddr *, unsigned);
#pragma aux probe_vector_set = \
    "mov ax,0201h" "mov dx,[esi]" "mov cx,[esi+2]" \
    "int 31h" "sbb eax,eax" \
    parm [esi] [ebx] value [eax] modify exact [eax ebx ecx edx]

static uint32_t probe_alloc(int *);
#pragma aux probe_alloc = \
    "mov bx,40h" "mov ax,0100h" "int 31h" "jnc short probe_alloc_ok" \
    "xor eax,eax" "jmp short probe_alloc_done" \
    "probe_alloc_ok:" "movzx edx,dx" "mov [esi],edx" "movzx eax,ax" "shl eax,4" \
    "probe_alloc_done:" \
    parm [esi] value [eax] modify exact [eax ebx edx]

static int probe_sink(void *unused, const uint8_t *bytes, unsigned count)
{
    (void)unused;
    if (Ferric_StreamMode) {
        if (Ferric_SplitState!=2 || count!=3) return 0;
        if (probe_stream_live && (bytes[0]&0xf0)==0x80 && probe_stream_off<2) {
            if (!Ferric_MPUQueueEvent(bytes,count)) return 0;
            ++probe_stream_off;
            return 1;
        }
        if ((bytes[0]&0xf0)!=0x90 || probe_note>=2) return 0;
        if (probe_stream_refuse && probe_note==1 && !probe_stream_retries) {
            ++probe_stream_retries;
            return 0; /* whole-event sink backpressure, never a partial enqueue */
        }
        if (!Ferric_MPUQueueEvent(bytes,count)) return 0;
        ++probe_note;
        return 1;
    }
    if (count != 3 || probe_note) return 0;
    if (probe_music && !Ferric_MPUQueueEvent(bytes,count)) return 0;
    memcpy(probe_pcm,bytes,3);
    ++probe_note;
    return 1;
}

static uint8_t probe_port_unlocked(uint16_t port, uint8_t value, uint16_t flags)
{
    if (Ferric_StreamMode && Ferric_SplitState &&
        (!probe_stream_live || Ferric_SplitState>2)) return (flags & TRAPF_OUT) ? value : 0xff;
    if (flags & TRAPF_OUT) {
        ++probe_out;
        {
            unsigned track = probe_bus.core.receive;
            (void)mpu401_bus_write(&probe_bus,port,value);
            if (probe_stream_live && Ferric_SplitState==2 && port==0x330 &&
                track<2 && probe_bus.core.receive==0xff &&
                probe_bus.core.track[track].count==3 &&
                (probe_bus.core.track[track].midi[0]&0xf0)==0x80) ++probe_live_refills;
        }
        if (!Ferric_SplitState && Ferric_StreamMode && port==0x330 && probe_bus.core.playing &&
            probe_bus.core.tempo==100 && probe_bus.core.timebase==120 &&
            probe_bus.core.active==3 && probe_bus.core.track[0].count==3 &&
            probe_bus.core.track[1].count==3 && probe_bus.core.track[0].delay &&
            probe_bus.core.track[1].delay && probe_bus.core.track[0].delay<8 &&
            probe_bus.core.track[1].delay<8) Ferric_SplitState = 1;
        if (probe_standard && probe_live && !probe_armed && port==0x330 &&
            probe_bus.core.playing && probe_bus.core.track[0].count==3) {
            probe_armed = 1;
            *probe_live = 1;
        }
    } else {
        ++probe_in;
        (void)mpu401_bus_read(&probe_bus,port,&value);
    }
    return value;
}
static uint8_t probe_port(uint16_t port,uint8_t value,uint16_t flags)
{
    uint8_t result;
    if (!probe_stream_live) return probe_port_unlocked(port,value,flags);
    if (probe_trylock(&probe_stream_lock)) {
        Ferric_SplitState = 4;
        return 0xff;
    }
    result = probe_port_unlocked(port,value,flags);
    probe_stream_lock = 0;
    return result;
}
/* Only the disposable timer handler owns 332h. No PIT/PIC register is
 * touched by this gate. Dispatch happens in V86 after the callback returns. */
static uint8_t probe_timer_gate(uint16_t port, uint8_t value, uint16_t flags)
{
    (void)port;
    if (flags & TRAPF_OUT) {
        if (probe_split && !Ferric_StreamMode && probe_ich && value==11 && !Ferric_SplitState) {
            Ferric_SplitState = 1;
            return value;
        }
        if (probe_split && value==12) {
            probe_ich_reply = Ferric_SplitState==3 ? 0x5c : 0x55;
            return value;
        }
        if (probe_period && probe_ich && (value==7 || value==8)) {
            probe_ich_observe(value==8);
            return value;
        }
        if (probe_live && value==2) {
            if (probe_armed || probe_in!=4 || probe_out!=8 || !probe_bus.core.playing)
                probe_async_error = 1;
            else {
                probe_armed = 1;
                *probe_live = 1;
            }
            return value;
        }
        if (probe_live && value==3) {
            *probe_live = 0;
            return value;
        }
        if (probe_live && value==5) {
            *probe_live = 0;
            probe_query = 1;
            return value;
        }
        if (probe_pic_dispatch && value==1) {
            PTRAP_SetPICPortTrap(0);
            probe_pic_dispatch = 0;
            if (probe_pic_stage==2 && !probe_async_error) ++probe_closed;
            else probe_async_error = 1;
            if (probe_live) *probe_live = 0;
            return value;
        }
        if (value!=1 || probe_delivery!=1 || probe_closed ||
            !mpu401_bus_eoi(&probe_bus,MPU401_EOI_SLAVE) ||
            !mpu401_bus_eoi(&probe_bus,MPU401_EOI_MASTER))
            probe_async_error = 1;
        else {
            ++probe_closed;
            if (probe_live) *probe_live = 0;
        }
        return value;
    }
    if (probe_period && probe_ich_reply) {
        uint8_t reply = probe_ich_reply;
        probe_ich_reply = 0;
        return reply;
    }
    if (probe_live && !*probe_live) {
        if (!probe_query) return 0xa7;
        probe_query = 0;
        if (!(probe_armed && !probe_async_error &&
            (probe_masks ? (probe_blocked_master && probe_blocked_slave &&
                (UntrappedIO_IN(0x21)&4)==probe_physical[0] &&
                (UntrappedIO_IN(0xa1)&2)==probe_physical[1]) : probe_ticks==2) &&
            probe_delivery==1 && probe_closed==1 &&
            probe_in==5 && probe_out==8 && probe_note==1 &&
            !memcmp(probe_pcm,"\x90\x3c\x64",3))) return 0;
        /* Rearm only after a fully checked transaction, never after a failure.
         * The next DOS client must reset and program the MPU for itself. */
        probe_armed = 0;
        probe_in = probe_out = probe_note = 0;
        probe_ticks = probe_delivery = probe_closed = 0;
        return 0x5a;
    }
    if (probe_clock) {
        (void)mpu401_bus_advance_us(&probe_bus,54925);
        if (probe_note || ++probe_ticks==24) *probe_live = 0;
        return 0; /* polling-only rehearsal, never inject IRQ9 */
    }
    if (++probe_ticks > (probe_masks ? 10 : 4)) {
        probe_async_error = 1;
        if (probe_standard && probe_live) *probe_live = 0;
        return 0;
    }
    (void)mpu401_bus_advance_us(&probe_bus,54925);
    if (probe_masks && probe_bus.irq_pending) {
        if (probe_shadow[0]) ++probe_blocked_master;
        else if (probe_shadow[1]) ++probe_blocked_slave;
    }
    if (!mpu401_bus_take_irq(&probe_bus,probe_shadow[0],probe_shadow[1],1)) return 0;
    if (probe_pic) {
        if ((PIC_GetISR(1)&2) || (PIC_GetISR(0)&4)) {
            probe_async_error = 1;
            if (probe_live) *probe_live = 0;
            return 0;
        }
        probe_pic_dispatch = 1;
        PTRAP_SetPICPortTrap(1);
    }
    ++probe_delivery;
    return 1;
}
static const PORT_TRAP_HANDLER probe_ports[] = {probe_port, probe_port, probe_timer_gate};

static void probe_outb(unsigned, unsigned);
#pragma aux probe_outb = "out dx,al" parm [edx] [eax] modify exact []
static unsigned probe_inb(unsigned);
#pragma aux probe_inb = "xor eax,eax" "in al,dx" parm [edx] value [eax] modify exact [eax]

/* Disposable 32-bit DPMI client control: install a PM vector, then prove
 * a timed MIDI request can traverse it. Explicit software dispatch here
 * deliberately makes no asynchronous delivery claim. */
#include <i86.h>
#include <dos.h>
static volatile unsigned probe_pm_seen, probe_pm_reply, probe_pm_active;
static volatile unsigned probe_pm_ticks, probe_pm_from_timer;
static void (__interrupt __far *probe_pm_prior_timer)(void);
static void __interrupt __far probe_pm_isr(void)
{
    probe_pm_reply = probe_inb(0x330);
    ++probe_pm_seen;
    if (probe_pm_active && probe_pm_ticks==2) ++probe_pm_from_timer;
}
static unsigned probe_pm_get(uint32_t *,uint16_t *,unsigned);
#pragma aux probe_pm_get = "mov ax,0204h" "int 31h" \
    "mov [esi],edx" "mov [edi],cx" "sbb eax,eax" \
    parm [esi] [edi] [ebx] value [eax] modify exact [eax ebx ecx edx]
static unsigned probe_pm_set(uint32_t,uint16_t,unsigned);
#pragma aux probe_pm_set = "mov ax,0205h" "int 31h" "sbb eax,eax" \
    parm [edx] [ecx] [ebx] value [eax] modify exact [eax ebx ecx edx]
static void probe_pm_dispatch(void);
#pragma aux probe_pm_dispatch = "int 71h" modify exact []
static unsigned probe_pm_timer_vector(void);
#pragma aux probe_pm_timer_vector = "mov ax,0400h" "int 31h" "movzx eax,dh" \
    value [eax] modify exact [eax ebx ecx edx]
static void __interrupt __far probe_pm_timer(void)
{
    if (probe_pm_active && probe_pm_ticks<2) {
        ++probe_pm_ticks;
        (void)mpu401_bus_advance_us(&probe_bus,54925);
        if (mpu401_bus_take_irq(&probe_bus,0,0,1)) probe_pm_dispatch();
    }
    /* Original PM timer owns the hardware acknowledgment. */
    _chain_intr(probe_pm_prior_timer);
}
static int probe_pm_rehearse(volatile const uint32_t *clock,int async)
{
    uint32_t old_offset, timer_offset, start;
    uint16_t old_selector, timer_selector;
    unsigned timer = probe_pm_timer_vector();
    unsigned long spin;
    int pass = 0, timer_hook = 0;
    probe_pm_seen = probe_pm_reply = probe_pm_ticks = probe_pm_from_timer = 0;
    probe_in = probe_out = probe_note = 0;
    if (probe_pm_get(&old_offset,&old_selector,0x71) ||
        probe_pm_set(_FP_OFF(probe_pm_isr),_FP_SEG(probe_pm_isr),0x71)) return 0;

    probe_outb(0x331,0xff);
    if (probe_inb(0x330)!=0xfe) goto done;
    probe_outb(0x331,0xec);
    if (probe_inb(0x330)!=0xfe) goto done;
    probe_outb(0x330,1);
    probe_outb(0x331,8);
    if (probe_inb(0x330)!=0xfe || probe_inb(0x330)!=0xf0) goto done;
    probe_outb(0x330,async ? 12 : 2);
    probe_outb(0x330,0x90);
    probe_outb(0x330,60);
    probe_outb(0x330,100);
    if (async) {
        if (timer!=8 || probe_pm_get(&timer_offset,&timer_selector,timer) ||
            !timer_selector) goto done;
        probe_pm_prior_timer = (void (__interrupt __far *)(void))MK_FP(timer_selector,timer_offset);
        if (probe_pm_set(_FP_OFF(probe_pm_timer),_FP_SEG(probe_pm_timer),timer)) goto done;
        timer_hook = 1;
        /* First run a timer tick without arming. An idle ISR cannot
         * dispatch the test's virtual MPU vector. */
        start = *clock;
        for (spin=0; spin<50000000UL && start==*clock; ++spin) {}
        if (start==*clock || probe_pm_seen || probe_note) goto done;
        probe_pm_active = 1;
        start = *clock;
        for (spin=0; spin<50000000UL && !probe_pm_seen && *clock-start<5; ++spin) {}
        probe_pm_active = 0;
        if (probe_pm_ticks!=2 || probe_pm_from_timer!=1) goto done;
        goto check;
    }
    start = *clock;
    for (spin=0; spin<50000000UL && start==*clock; ++spin) {}
    if (start==*clock || probe_pm_seen ||
        mpu401_bus_advance_us(&probe_bus,54925)!=10 ||
        probe_note!=1 || memcmp(probe_pcm,"\x90\x3c\x64",3) ||
        !mpu401_bus_take_irq(&probe_bus,0,0,1)) goto done;
    probe_pm_dispatch();
check:
    pass = probe_note==1 && !memcmp(probe_pcm,"\x90\x3c\x64",3) &&
         probe_pm_seen==1 && probe_pm_reply==0xf0 &&
        mpu401_bus_eoi(&probe_bus,MPU401_EOI_SLAVE) &&
        mpu401_bus_eoi(&probe_bus,MPU401_EOI_MASTER) &&
        !mpu401_bus_take_irq(&probe_bus,0,0,1);
done:
    probe_pm_active = 0;
    if ((timer_hook && probe_pm_set(timer_offset,timer_selector,timer)) ||
        probe_pm_set(old_offset,old_selector,0x71)) {
        printf("MPUIRQ: protected-mode vector restore failed; halt disposable VM\n");
        for (;;) {}
    }
    if (pass) printf("MPUIRQ: %s timed protected-mode INT 71h PASS\n",
                     async ? "asynchronous timer" : "cooperative");
    else if (async) printf("MPUIRQ: PM timer unavailable ticks=%u seen=%u from_timer=%u\n",
                           probe_pm_ticks,probe_pm_seen,probe_pm_from_timer);
    return pass;
}

static unsigned probe_word(unsigned byte)
{
    return irq_blob[byte] | ((unsigned)irq_blob[byte+1] << 8);
}

/* Shared-trap CI fixture. Own only the MPU pair and fixture gate;
 * VSBHDA configures its regular SB16 trap table and backend as usual. */
static int probe_coex, probe_coex_sel = -1, probe_coex_timer;
static uint32_t probe_coex_linear;
static __dpmi_raddr probe_coex_old_timer;

static int probe_coex_prepare(void)
{
    volatile uint8_t *code;
    if (probe_pic && !probe_pic_registered) return 0;
    if (probe_masks) {
        probe_shadow[0] = probe_physical[0] = UntrappedIO_IN(0x21)&4;
        probe_shadow[1] = probe_physical[1] = UntrappedIO_IN(0xa1)&2;
    }
    if (!dwDS) dwDS = probe_stack_selector();
    if (!dwDS || !__djgpp_stack_top || sizeof(irq_blob)>256) return 0;
    probe_coex_linear = probe_alloc(&probe_coex_sel);
    if (!probe_coex_linear) return 0;
    code = NearPtr(probe_coex_linear);
    memcpy(NearPtr(probe_coex_linear),irq_blob,sizeof(irq_blob));
    probe_live = code+probe_word(16);
    mpu401_bus_init(&probe_bus,0x330,probe_sink,NULL);
    return PTRAP_AddRange(0x330,7,probe_ports);
}

static int probe_coex_start(void)
{
    __dpmi_raddr hook;
    if (probe_vector_get(&probe_coex_old_timer,0x1c) ||
        !probe_coex_old_timer.v86.segment ||
        probe_coex_old_timer.v86.segment==(probe_coex_linear>>4)) return 0;
    WriteLinearD(probe_coex_linear+probe_word(12),probe_coex_old_timer.segofs);
    hook.v86.segment = (uint16_t)(probe_coex_linear>>4);
    hook.v86.offset = (uint16_t)probe_word(10);
    if (probe_vector_set(&hook,0x1c)) return 0;
    probe_coex_timer = 1;
    probe_resident = 1;
    return 1;
}

static void probe_coex_restore(void)
{
    if (probe_live) *probe_live = 0;
    if (probe_coex_timer && probe_vector_set(&probe_coex_old_timer,0x1c)) {
        printf("MPUSB: timer restore failed; halt disposable VM\n");
        for (;;) {}
    }
    if (probe_coex_sel>=0) __dpmi_free_dos_memory(probe_coex_sel);
}

static int ferric_mpu_rehearse(int mode)
{
    int sel = -1, code_sel = -1, trap_cleanup = 0, vector_set = 0, rm_setup = 0;
    int stage = 1, timer_set = 0, real_mode = mode != 0;
    __dpmi_raddr old_vec, vec, old_timer, hook;
    const char *label = mode==2 ? "RM active timer vector 71h" :
                                   real_mode ? "RM QPI timed vector 71h" : "PM HDPMI port traps";
    __dpmi_regs r;
    uint32_t lin = 0, tick;
    volatile const uint32_t *bios_ticks = NearPtr(0x46c);
    volatile uint8_t *code;
    unsigned long spins;
    _linear_psp = _get_linear_psp();
    __djgpp_stack_top = _get_stack_top();
    dwDS = probe_stack_selector();
    if (!dwDS || !__djgpp_stack_top) goto done;
    _linear_rmstack = probe_alloc(&sel);
    if (!_linear_rmstack) goto done;
    mpu401_bus_init(&probe_bus,0x330,probe_sink,NULL);
    if (!PTRAP_AddRange(0x330,mode>=2 ? 7 : 3,probe_ports)) goto done;

    stage = 2;
    if (real_mode) {
        if (PTRAP_GetQEMMVersion() < 0x703 || !PTRAP_Init_RM()) goto done;
        rm_setup = 1;
    } else if (!PTRAP_DetectHDPMI()) goto done;

    stage = 3;
    trap_cleanup = 1; /* a partial install still owns resources */
    if (!PTRAP_Install_PortTraps(real_mode,!real_mode)) goto done;
    stage = 4;
    if (!real_mode) {
        if (probe_inb(0x331)!=0xbf) goto done;
        probe_outb(0x331,0xac);
        if (probe_inb(0x330)!=0xfe || probe_inb(0x330)!=0x15 ||
            probe_in!=3 || probe_out!=1) goto done;
        stage = 12;
        if (!probe_pm_rehearse(bios_ticks,0)) goto done;
        stage = 13;
        if (!probe_pm_rehearse(bios_ticks,1)) goto done;
        stage = 0;
        goto done;
    }

    /* Code and callback stack are separate DOS allocations. */
    lin = probe_alloc(&code_sel);
    if (!lin) goto done;
    code = NearPtr(lin);
    if (sizeof(irq_blob) > 256) goto done;
    memcpy(NearPtr(lin),irq_blob,sizeof(irq_blob));
    if (mode==3) {
        stage = 11;
        if (!PTRAP_DetectHDPMI() || probe_vector_get(&old_timer,0x1c) ||
            !old_timer.v86.segment || old_timer.v86.segment==(lin>>4)) goto done;
        WriteLinearD(lin+probe_word(12),old_timer.segofs);
        hook.v86.segment = (uint16_t)(lin>>4);
        hook.v86.offset = (uint16_t)probe_word(10);
        probe_live = code+probe_word(16);
        if (probe_vector_set(&hook,0x1c)) goto done;
        /* Keep allocations and trap/vector ownership until the scratch
         * VM powers off. The separate DOS client installs guest INT 71h. */
        probe_resident = 1;
        printf("MPUIRQ: %s\n","resident V86 test installed");
        return 0;
    }
    if (probe_vector_get(&old_vec,MPU401_GUEST_INT)) goto done;
    if (old_vec.v86.segment == (lin >> 4)) goto done;
    vec.v86.segment = (uint16_t)(lin >> 4);
    vec.v86.offset = (uint16_t)probe_word(2);
    if (probe_vector_set(&vec,MPU401_GUEST_INT)) goto done;
    vector_set = 1;

    stage = 5;
    memset(&r,0,sizeof(r));
    r.x.cs = vec.v86.segment;
    r.x.ip = (uint16_t)probe_word(0);
    r.h.bl = mode==2 ? 12 : 2;
    r.x.flags = 0x202;
    if (__dpmi_simulate_real_mode_procedure_retf(&r) ||
        r.x.ax != 0x4d50 || probe_in!=4 || probe_out!=8 ||
        code[probe_word(4)] || probe_note) goto done;

    if (mode==2) {
        stage = 9;
        if (probe_vector_get(&old_timer,0x1c) || !old_timer.v86.segment ||
            old_timer.v86.segment==vec.v86.segment) goto done;
        WriteLinearD(lin+probe_word(12),old_timer.segofs);
        hook.v86.segment = vec.v86.segment;
        hook.v86.offset = (uint16_t)probe_word(10);
        if (probe_vector_set(&hook,0x1c)) goto done;
        timer_set = 1;
        stage = 10;
        memset(&r,0,sizeof(r));
        r.x.cs = vec.v86.segment;
        r.x.ip = (uint16_t)probe_word(8);
        r.x.flags = 0x202;
        if (__dpmi_simulate_real_mode_procedure_retf(&r) ||
            r.x.ax!=0x4d41 || code[probe_word(4)]!=1 ||
            code[probe_word(6)]!=0xf0 || code[probe_word(14)]!=1 ||
            probe_ticks!=2 || probe_delivery!=1 || probe_closed!=1 ||
            probe_async_error || probe_note!=1 || probe_in!=5 || probe_out!=8 ||
            memcmp(probe_pcm,"\x90\x3c\x64",3)) goto done;
        stage = 0;
        goto done;
    }

    /* Observe an independent BIOS tick. No guest MPU poll after arming.
     * This deliberately coarse foreground clock is not a resident timer. */
    stage = 6;
    tick = *bios_ticks;
    for (spins=0; spins<50000000UL && tick==*bios_ticks; ++spins) {}
    if (tick==*bios_ticks ||
        mpu401_bus_advance_us(&probe_bus,54925)!=10 ||
        probe_note!=1 || memcmp(probe_pcm,"\x90\x3c\x64",3) ||
        mpu401_bus_take_irq(&probe_bus,0,2,1) ||
        !mpu401_bus_take_irq(&probe_bus,0,0,1)) goto done;

    stage = 7;
    memset(&r,0,sizeof(r));
    r.x.flags = 0x202;
    if (__dpmi_simulate_real_mode_interrupt(MPU401_GUEST_INT,&r) ||
        code[probe_word(4)]!=1 || code[probe_word(6)]!=0xf0 ||
        probe_in!=5 ||
        !mpu401_bus_eoi(&probe_bus,MPU401_EOI_SLAVE) ||
        !mpu401_bus_eoi(&probe_bus,MPU401_EOI_MASTER) ||
        mpu401_bus_take_irq(&probe_bus,0,0,1)) goto done;
    stage = 0;

done:
    if (timer_set && probe_vector_set(&old_timer,0x1c)) {
        printf("MPUIRQ: timer restore failed; halt disposable VM\n");
        for (;;) {}
    }
    if (vector_set && probe_vector_set(&old_vec,MPU401_GUEST_INT)) {
        printf("MPUIRQ: vector restore failed; halt disposable VM\n");
        for (;;) {}
    }
    if ((trap_cleanup || rm_setup) &&
        !PTRAP_Uninstall_PortTraps(rm_setup,!real_mode && trap_cleanup)) {
        printf("MPUIRQ: trap restore failed; halt disposable VM\n");
        for (;;) {}
    }
    if (code_sel >= 0 && __dpmi_free_dos_memory(code_sel)) stage = 8;
    if (sel >= 0 && _linear_rmstack && __dpmi_free_dos_memory(sel)) stage = 8;
    if (stage) printf("MPUIRQ: %s stage=%d in=%u out=%u note=%u ticks=%u dispatch=%u eoi=%u FAIL\n",
                      label,stage,probe_in,probe_out,probe_note,probe_ticks,probe_delivery,probe_closed);
    /* VSBHDA's VIO printf honors DOS stdout redirection. libc puts does
     * not use that channel, so a successful run can be invisible on COM1. */
    else printf("MPUIRQ: %s PASS in=%u out=%u note=%u ticks=%u dispatch=%u eoi=%u\n",
                label,probe_in,probe_out,probe_note,probe_ticks,probe_delivery,probe_closed);
    return stage != 0;
}
