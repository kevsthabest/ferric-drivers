/* SPDX-License-Identifier: GPL-2.0-only
 * Read-only ISO-9660 and single-BIN mixed-mode CUE image parser and
 * transport-independent disc geometry / sector access interface.
 *
 * Designed for both host C99 verification and Open Watcom DOS builds:
 * no dynamic allocation, bounded arithmetic, and strict rejection of
 * ambiguous or unsupported layouts.
 */
#ifndef FERRIC_CDIMAGE_H
#define FERRIC_CDIMAGE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define CDIMAGE_ISO_SECTOR_SIZE     2048U
#define CDIMAGE_RAW_SECTOR_SIZE     2352U
#define CDIMAGE_MODE1_DATA_OFFSET   16U
#define CDIMAGE_MAX_TRACKS          99U
#define CDIMAGE_MAX_FILENAME        128U
#define CDIMAGE_MSF_LEADIN_FRAMES   150UL   /* 00:02:00 Red Book offset */
#define CDIMAGE_MAX_LBA             449849UL /* 99:59:74 minus 150 frames */
#define CDIMAGE_FRAMES_PER_SEC      75UL
#define CDIMAGE_SECS_PER_MIN        60UL
#define CDIMAGE_FRAMES_PER_MIN      (CDIMAGE_FRAMES_PER_SEC * CDIMAGE_SECS_PER_MIN)

/* Disc capabilities reported to DOS CD-ROM redirector (SHSUCDX/MSCDEX). */
#define CDIMAGE_CAP_DATA            0x01U
#define CDIMAGE_CAP_AUDIO           0x02U

enum cdimage_error {
    CDIMAGE_OK = 0,
    CDIMAGE_ERR_ARG = -1,
    CDIMAGE_ERR_SYNTAX = -2,
    CDIMAGE_ERR_UNSUPPORTED = -3,
    CDIMAGE_ERR_MULTIFILE = -4,
    CDIMAGE_ERR_TRACK_ORDER = -5,
    CDIMAGE_ERR_INDEX_ORDER = -6,
    CDIMAGE_ERR_BOUNDS = -7,
    CDIMAGE_ERR_ALIGNMENT = -8,
    CDIMAGE_ERR_TRUNCATED = -9,
    CDIMAGE_ERR_BAD_PVD = -10,
    CDIMAGE_ERR_NOT_DATA = -11,
    CDIMAGE_ERR_NOT_AUDIO = -12,
    CDIMAGE_ERR_IO = -13
};

enum cdimage_kind {
    CDIMAGE_KIND_NONE = 0,
    CDIMAGE_KIND_ISO = 1,
    CDIMAGE_KIND_BIN_CUE = 2
};

enum cdimage_track_type {
    CDIMAGE_TRACK_DATA_2048 = 1,
    CDIMAGE_TRACK_MODE1_2352 = 2,
    CDIMAGE_TRACK_AUDIO = 3
};

struct cdimage_msf {
    uint8_t minute;
    uint8_t second;
    uint8_t frame;
};

struct cdimage_track {
    uint8_t number;         /* 1..99 */
    uint8_t type;           /* enum cdimage_track_type */
    uint8_t has_index00;    /* 1 if INDEX 00 was specified */
    uint8_t control_adr;    /* Red Book Q-subchannel control/ADR (0x41 data, 0x01 audio) */
    uint32_t index00_lba;   /* Start of pregap if has_index00, else == index01_lba */
    uint32_t index01_lba;   /* Start of playable track data/audio (0-based file LBA) */
    uint32_t end_lba;       /* Exclusive end LBA (next track's index00 or lead_out_lba) */
};

struct cdimage_disc {
    uint8_t kind;           /* enum cdimage_kind */
    uint8_t capabilities;   /* bitmask of CDIMAGE_CAP_* */
    uint8_t first_track;    /* 1..99 */
    uint8_t last_track;     /* 1..99 */
    uint8_t track_count;    /* 1..CDIMAGE_MAX_TRACKS */
    uint16_t sector_size;   /* 2048 or 2352 */
    uint32_t lead_out_lba;  /* Total sectors in backing image (exclusive end) */
    uint64_t image_bytes;   /* Backing image file size in bytes */
    char bin_filename[CDIMAGE_MAX_FILENAME];
    struct cdimage_track tracks[CDIMAGE_MAX_TRACKS];
};

/* Transport-independent read-only backing reader callback. */
typedef int (*cdimage_read_fn)(void *ctx, uint64_t offset, void *buf, size_t len);

/* MSF <-> LBA helpers (Red Book 00:02:00 == LBA 0). */
int cdimage_msf_to_lba(uint8_t m, uint8_t s, uint8_t f, uint32_t *out_lba);
int cdimage_lba_to_msf(uint32_t lba, struct cdimage_msf *out_msf);

/*
 * Parse and validate a standalone 2048-byte ISO-9660 image.
 * Scans for a Primary Volume Descriptor ("CD001") beginning at sector 16
 * (maximum 256 descriptors), checking 2048-byte blocks and volume bounds. Exposes CDIMAGE_CAP_DATA only.
 */
int cdimage_open_iso(struct cdimage_disc *disc,
                     uint64_t image_bytes,
                     cdimage_read_fn read_fn,
                     void *read_ctx);

/*
 * Parse a single-BIN CUE sheet and validate against bin_bytes. With a
 * non-NULL reader, verify the first data track's ISO descriptor sequence.
 * A NULL reader is for geometry inspection only, not mounting. Both opens
 * leave a non-NULL output empty on failure.
 * Supports:
 *   - Single FILE "..." BINARY (rejects multi-file CUE and non-BINARY)
 *   - TRACK NN MODE1/2352 and TRACK NN AUDIO
 *   - INDEX 00 / INDEX 01 (monotonic, within BIN bounds)
 * Explicitly rejects:
 *   - PREGAP / POSTGAP (would synthesize unbacked sectors)
 *   - MODE2/..., CDI/..., CDG, or unknown track modes
 *   - Non-2352-aligned or truncated BIN files
 *   - Out-of-order tracks or indices
 */
int cdimage_open_cue(struct cdimage_disc *disc,
                     const char *cue_text,
                     size_t cue_len,
                     uint64_t bin_bytes,
                     cdimage_read_fn read_fn,
                     void *read_ctx);

/* Locate the track covering a given LBA (returns NULL if out of range). */
const struct cdimage_track *cdimage_find_track(const struct cdimage_disc *disc,
                                               uint32_t lba);

/*
 * Read one cooked 2048-byte data sector.
 * Works for ISO (2048-byte) and BIN/CUE MODE1/2352 (extracts bytes [16..2063]).
 * Refuses audio tracks with CDIMAGE_ERR_NOT_DATA and out-of-range LBAs.
 */
int cdimage_read_data_sector(const struct cdimage_disc *disc,
                             cdimage_read_fn read_fn,
                             void *read_ctx,
                             uint32_t lba,
                             uint8_t out_2048[CDIMAGE_ISO_SECTOR_SIZE]);

/*
 * Validate an audio playback range [start_lba, start_lba + sector_count).
 * Refuses ISO-only discs, out-of-range requests, or any range touching a
 * data track with CDIMAGE_ERR_NOT_AUDIO / CDIMAGE_ERR_BOUNDS.
 */
int cdimage_validate_audio_range(const struct cdimage_disc *disc,
                                 uint32_t start_lba,
                                 uint32_t sector_count);

/*
 * Read one raw 2352-byte Red Book PCM audio sector.
 * Validates that lba lies inside an AUDIO track before reading.
 */
int cdimage_read_audio_sector(const struct cdimage_disc *disc,
                              cdimage_read_fn read_fn,
                              void *read_ctx,
                              uint32_t lba,
                              uint8_t out_2352[CDIMAGE_RAW_SECTOR_SIZE]);

#ifdef __cplusplus
}
#endif

#endif /* FERRIC_CDIMAGE_H */
