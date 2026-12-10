/* SPDX-License-Identifier: GPL-2.0-only
 * Standalone 32-bit VSBHDA backend for an ALIASET.JLM (FD0D) prepared ALi M5451.
 * Uses unified FD0B FRES ownership and fail-closed DMA/IRQ stop verification.
 */
#include <stddef.h>
#include <stdint.h>
#include <conio.h>
#include <stdio.h>
#include "AUISTRUC.H"
#include "LINEAR.H"
#include "DMABUFF.H"
#include "AC97MIX.H"
#include "DPMIDRV.H"
#include "alilease.h"

#define STAND_DDB      0xfd0dU
#define STAND_MARKER   0x414cU
#define STAND_VERSION  0x0000U
#define STAND_PLAYBACK 0x0004U
#define STAND_MAGIC    0x504cU
#define STAND_ABI      0x0100U

struct ali_stand_card {
    struct cardmem_s dma;
    struct ali_lease lease;
    unsigned port, revision, size;
};

extern unsigned int _linear_rmstack;
extern unsigned char bOMode;

static int prepare_standalone(struct ali_stand_card *card)
{
    __dpmi_regs lookup = {0}, version = {0}, grant = {0};
    volatile unsigned char *scratch;
    unsigned char saved[3];
    int error;
    if (_linear_rmstack < 0x500UL || _linear_rmstack > 0x9fffdUL) {
        printf("ALISTAND: no conventional DOS transfer buffer\n");
        return 0;
    }
    scratch = NearPtr(_linear_rmstack);
    saved[0] = scratch[0]; saved[1] = scratch[1]; saved[2] = scratch[2];
    scratch[0] = 0xcd; scratch[1] = 0x2f; scratch[2] = 0xcb;
    lookup.x.cs = _linear_rmstack >> 4;
    lookup.x.ip = _linear_rmstack & 15;
    lookup.x.ax = 0x1684;
    lookup.x.bx = STAND_DDB;
    error = __dpmi_simulate_real_mode_procedure_retf(&lookup);
    scratch[0] = saved[0]; scratch[1] = saved[1]; scratch[2] = saved[2];
    if (error || !(lookup.x.es | lookup.x.di)) {
        printf("ALISTAND: ALIASET.JLM (FD0D) not loaded\n");
        return 0;
    }
    version.x.cs = lookup.x.es;
    version.x.ip = lookup.x.di;
    version.x.ax = STAND_VERSION;
    if (__dpmi_simulate_real_mode_procedure_retf(&version) ||
        (version.x.flags & 1) || version.x.ax != STAND_ABI ||
        version.x.bx != STAND_DDB || version.x.dx != STAND_MARKER) {
        printf("ALISTAND: provider ABI mismatch\n");
        return 0;
    }
    grant.x.cs = lookup.x.es;
    grant.x.ip = lookup.x.di;
    grant.x.ax = STAND_PLAYBACK;
    grant.x.cx = STAND_MAGIC;
    if (__dpmi_simulate_real_mode_procedure_retf(&grant) ||
        (grant.x.flags & 1) || grant.x.ax != 0 ||
        grant.x.dx != STAND_MARKER || grant.x.cx != 0x0b01U) {
        printf("ALISTAND: playback grant refused AX=%X\n", (unsigned)grant.x.ax);
        return 0;
    }
    card->port = grant.x.bx;
    card->revision = grant.x.cx & 0xffU;
    printf("ALISTAND: port=%X IRQ=11 rev=%u\n", card->port, card->revision);
    return card->port >= 0x1000 && card->port <= 0xfe00 && !(card->port & 255U);
}

static int detect(struct audioout_info_s *aui)
{
    struct ali_stand_card *card = aui->card_private_data;
    unsigned period = aui->card_period_size ? aui->card_period_size : 512;
    struct ali_grant g;
    struct ali_ring r;

    bOMode = 1;
    printf("ALISTAND: detecting via ALIASET.JLM\n");
    if (period > 65536 || (period & 3U) || !prepare_standalone(card))
        return 0;

    card->size = 2 * period;
    if (!MDma_alloc_cardmem(&card->dma, card->size)) {
        printf("ALISTAND: DMA allocation failed\n");
        card->port = 0;
        return 0;
    }

    g.ticket = 1;
    g.id = 0x545110b9UL;
    g.port = (uint16_t)card->port;
    g.bdf = 6U << 3;
    g.revision = (uint8_t)card->revision;
    g.irq = 11;
    g.voice = 0;
    g.kind = ALI_PLAYBACK;

    r.start = (uint32_t)card->dma.physicalptr;
    r.bytes = card->size;
    r.period = period;
    r.last_routed_byte = ALI_DMA_LAST;
    r.pinned = 1;
    r.irq_handler_ready = 1;

    if (!ali_bind(&card->lease, &g, &r)) {
        printf("ALISTAND: DMA buffer outside 30-bit M5451 aperture\n");
        MDma_free_cardmem(&card->dma);
        card->port = 0;
        return 0;
    }

    aui->card_irq = 11;
    aui->card_buffers = 2;
    aui->card_pDmaBuffer = card->dma.pMem;
    return 1;
}

static int stop_verified(struct ali_stand_card *card)
{
    unsigned p = card->port;
    unsigned i;
    outpd(p + 0xa4, 0);
    outpd(p + 0x84, 1);
    outpd(p + 0x98, 1);
    outpd(p + 0xb0, 0x8c00);
    for (i = 0; i < 4096; i++) {
        if ((inpd(p + 0x80) & 1U) == 0 && (inpd(p + 0xa4) & 1U) == 0) {
            outpd(p + 0x98, 1);
            return 1;
        }
    }
    return 0;
}

static void stop(struct audioout_info_s *aui)
{
    struct ali_stand_card *card = aui->card_private_data;
    if (card && card->port)
        (void)stop_verified(card);
}

static void close_card(struct audioout_info_s *aui)
{
    struct ali_stand_card *card = aui->card_private_data;
    if (!card || !card->port)
        return;
    if (card->lease.phase == ALI_ARMED) {
        if (stop_verified(card)) {
            struct ali_stop receipt;
            receipt.ticket = card->lease.grant.ticket;
            receipt.start = card->lease.ring.start;
            receipt.bytes = card->lease.ring.bytes;
            receipt.evidence = ALI_STOP_ALL;
            (void)ali_accept_stop(&card->lease, &receipt);
        }
        /* Fail closed: keep DMA buffer pinned and port intact if stop unverified. */
        if (!ali_can_release_resources(&card->lease))
            return;
    } else if (!stop_verified(card)) {
        return;
    }
    MDma_free_cardmem(&card->dma);
    card->port = 0;
}

static void setrate(struct audioout_info_s *aui)
{
    struct ali_stand_card *card = aui->card_private_data;
    if (aui->freq_card < 4000) aui->freq_card = 4000;
    if (aui->freq_card > 48000) aui->freq_card = 48000;
    MDma_initbuf(aui, card->size);
}

static void start(struct audioout_info_s *aui)
{
    struct ali_stand_card *card = aui->card_private_data;
    unsigned p = card->port;
    unsigned delta = (aui->freq_card * 4096UL + 24000) / 48000;
    if (card->lease.phase == ALI_BOUND) {
        if (!ali_begin_arm(&card->lease, &card->lease.grant))
            return;
    } else if (card->lease.phase != ALI_ARMED) {
        return;
    }
    (void)stop_verified(card);
    outp(p + 0xa0, 0);
    outpd(p + 0xe0, 0);
    outpd(p + 0xe4, card->dma.physicalptr);
    outpd(p + 0xe8, ((card->size / 4 - 1) << 16) | delta);
    outpd(p + 0xf0, 0x8000f000);
    outpd(p + 0xf4, 0x30000000);
    outpd(p + 0xf8, 0x30000000);
    outpd(p + 0xa0, inpd(p + 0xa0) | 0x3000);
    outpd(p + 0xa4, 1);
    outpd(p + 0x80, 1);
}

static unsigned position(struct audioout_info_s *aui)
{
    struct ali_stand_card *card = aui->card_private_data;
    outp(card->port + 0xa0, 0);
    return (inpw(card->port + 0xe2) * 4U) % card->size;
}

static int interrupt_card(struct ali_stand_card *card)
{
    unsigned p = card->port;
    unsigned misc = inpd(p + 0xb0);
    unsigned voice = (misc & 0x20) && (inpd(p + 0x98) & 1);
    if (voice) outpd(p + 0x98, 1);
    if (misc & 0x8c00) outpd(p + 0xb0, misc & 0x8c00);
    return voice;
}

static int codec_ready(unsigned p, unsigned reg)
{
    unsigned i, tick = inpd(p + 0xc8);
    for (i = 0; i < 65536; ++i)
        if (!(inpd(p + reg) & 0x8000) && inpd(p + 0xc8) != tick)
            return 1;
    return 0;
}

static void mixer_write(struct audioout_info_s *aui, unsigned long reg, unsigned long val)
{
    struct ali_stand_card *card = aui->card_private_data;
    if (reg < 0x80 && codec_ready(card->port, 0x40))
        outpd(card->port + 0x40, (val << 16) | 0x8000 | reg |
              (card->revision == 2 ? 0x100 : 0));
}

static unsigned long mixer_read(struct audioout_info_s *aui, unsigned long reg)
{
    struct ali_stand_card *card = aui->card_private_data;
    unsigned offset = card->revision == 2 ? 0x40 : 0x44;
    if (reg >= 0x80 || !codec_ready(card->port, offset)) return 0xffff;
    outpd(card->port + offset, 0x8000 | reg);
    if (!codec_ready(card->port, offset)) return 0xffff;
    return inpd(card->port + offset) >> 16;
}

const struct sndcard_info_s ALISTAND_sndcard_info = {
    "ALISTAND", 0, detect, start, stop, close_card, setrate,
    NULL, position, interrupt_card, mixer_write, mixer_read,
    aucards_ac97chan_mixerset, sizeof(struct ali_stand_card)
};
