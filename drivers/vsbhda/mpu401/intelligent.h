/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_MPU401_INTELLIGENT_H
#define FERRIC_MPU401_INTELLIGENT_H
#include <stdint.h>

/* Called synchronously; return nonzero only after accepting the whole packet. */
typedef int (*mpu401_sink)(void *context, const uint8_t *bytes, unsigned count);

struct mpu401_track {
    uint8_t delay, count, midi[3], running;
};
#define MPU401_MAX_STEP_US 100000UL
#define MPU401_DIRECT_CAP 256u

struct mpu401 {
    struct mpu401_track track[8];
    uint8_t fifo[16], head, count, cursor;
    uint16_t requests;
    uint8_t uart, playing, selected, active, offered, receive;
    uint8_t argument, used, length, tempo, timebase;
    uint8_t direct[MPU401_DIRECT_CAP], direct_running[8], direct_command;
    uint16_t direct_count, direct_length;
    uint32_t phase;
    mpu401_sink sink;
    void *context;
};

void mpu401_init(struct mpu401 *, mpu401_sink, void *);
uint8_t mpu401_status(const struct mpu401 *);
uint8_t mpu401_read(struct mpu401 *);
/* Return zero for unsupported commands or a busy receive queue. */
int mpu401_command(struct mpu401 *, uint8_t);
/* Return zero for an unsupported or out-of-sequence byte. */
int mpu401_data(struct mpu401 *, uint8_t);
/* Advance a bounded interval from an independent monotonic clock.
   Returns the number of elapsed musical ticks serviced. No ticks on
   rejected intervals (> MPU401_MAX_STEP_US) or while stopped. */
unsigned mpu401_advance_us(struct mpu401 *, uint32_t elapsed_us);
/* One raw musical tick, useful for unit tests. */
void mpu401_tick(struct mpu401 *);
#endif
