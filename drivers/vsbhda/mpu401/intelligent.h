/* SPDX-License-Identifier: GPL-2.0-only */
#ifndef FERRIC_MPU401_INTELLIGENT_H
#define FERRIC_MPU401_INTELLIGENT_H
#include <stdint.h>

/* Called synchronously; return nonzero only after accepting the whole packet. */
typedef int (*mpu401_sink)(void *context, const uint8_t *bytes, unsigned count);

struct mpu401_track {
    uint8_t delay, count, midi[3], running;
};
struct mpu401 {
    struct mpu401_track track[8];
    uint8_t fifo[16], head, count, cursor;
    uint16_t requests;
    uint8_t uart, playing, selected, active, offered, receive;
    uint8_t argument, used, length, tempo, timebase;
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
/* One scheduler tick at the current timebase, supplied by a future caller. */
void mpu401_tick(struct mpu401 *);
#endif
