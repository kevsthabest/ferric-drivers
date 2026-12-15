/* SPDX-License-Identifier: GPL-2.0-only
 * Read-only ISO-9660 and single-BIN mixed-mode CUE image parser.
 */
#include "cdimage.h"
#include <string.h>

static char to_upper_ascii(char c)
{
    if (c >= 'a' && c <= 'z') {
        return (char)(c - ('a' - 'A'));
    }
    return c;
}

static int str_ieq(const char *a, const char *b)
{
    while (*a && *b) {
        if (to_upper_ascii(*a) != to_upper_ascii(*b)) {
            return 0;
        }
        ++a;
        ++b;
    }
    return *a == '\0' && *b == '\0';
}

static int parse_u8_dec(const char *s, size_t len, uint8_t *out)
{
    unsigned val = 0;
    size_t i;
    if (len == 0 || len > 3) {
        return 0;
    }
    for (i = 0; i < len; ++i) {
        if (s[i] < '0' || s[i] > '9') {
            return 0;
        }
        val = val * 10U + (unsigned)(s[i] - '0');
        if (val > 255U) {
            return 0;
        }
    }
    *out = (uint8_t)val;
    return 1;
}

/* Parse CUE MM:SS:FF timestamp into raw file LBA (00:00:00 == 0). */
static int parse_cue_msf_to_file_lba(const char *tok, uint32_t *out_lba)
{
    const char *c1;
    const char *c2;
    uint8_t m = 0, s = 0, f = 0;
    uint32_t lba;

    if (!tok || !out_lba) {
        return CDIMAGE_ERR_ARG;
    }
    c1 = strchr(tok, ':');
    if (!c1) {
        return CDIMAGE_ERR_SYNTAX;
    }
    c2 = strchr(c1 + 1, ':');
    if (!c2 || strchr(c2 + 1, ':') != NULL) {
        return CDIMAGE_ERR_SYNTAX;
    }
    if (!parse_u8_dec(tok, (size_t)(c1 - tok), &m) ||
        !parse_u8_dec(c1 + 1, (size_t)(c2 - (c1 + 1)), &s) ||
        !parse_u8_dec(c2 + 1, strlen(c2 + 1), &f)) {
        return CDIMAGE_ERR_SYNTAX;
    }
    if (m > 99U || s >= CDIMAGE_SECS_PER_MIN || f >= CDIMAGE_FRAMES_PER_SEC) {
        return CDIMAGE_ERR_BOUNDS;
    }
    lba = (uint32_t)m * CDIMAGE_FRAMES_PER_MIN +
          (uint32_t)s * CDIMAGE_FRAMES_PER_SEC +
          (uint32_t)f;
    if (lba > CDIMAGE_MAX_LBA) {
        return CDIMAGE_ERR_BOUNDS;
    }
    *out_lba = lba;
    return CDIMAGE_OK;
}

int cdimage_msf_to_lba(uint8_t m, uint8_t s, uint8_t f, uint32_t *out_lba)
{
    uint32_t total;
    if (!out_lba) {
        return CDIMAGE_ERR_ARG;
    }
    if (m > 99U || s >= CDIMAGE_SECS_PER_MIN || f >= CDIMAGE_FRAMES_PER_SEC) {
        return CDIMAGE_ERR_BOUNDS;
    }
    total = (uint32_t)m * CDIMAGE_FRAMES_PER_MIN +
            (uint32_t)s * CDIMAGE_FRAMES_PER_SEC +
            (uint32_t)f;
    if (total < CDIMAGE_MSF_LEADIN_FRAMES) {
        return CDIMAGE_ERR_BOUNDS;
    }
    *out_lba = total - CDIMAGE_MSF_LEADIN_FRAMES;
    return CDIMAGE_OK;
}

int cdimage_lba_to_msf(uint32_t lba, struct cdimage_msf *out_msf)
{
    uint32_t total;
    if (!out_msf) {
        return CDIMAGE_ERR_ARG;
    }
    if (lba > CDIMAGE_MAX_LBA) {
        return CDIMAGE_ERR_BOUNDS;
    }
    total = lba + CDIMAGE_MSF_LEADIN_FRAMES;
    out_msf->minute = (uint8_t)(total / CDIMAGE_FRAMES_PER_MIN);
    total %= CDIMAGE_FRAMES_PER_MIN;
    out_msf->second = (uint8_t)(total / CDIMAGE_FRAMES_PER_SEC);
    out_msf->frame = (uint8_t)(total % CDIMAGE_FRAMES_PER_SEC);
    return CDIMAGE_OK;
}

static uint32_t read_le32(const uint8_t *p)
{
    return (uint32_t)p[0] |
           ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) |
           ((uint32_t)p[3] << 24);
}

static uint32_t read_be32(const uint8_t *p)
{
    return ((uint32_t)p[0] << 24) |
           ((uint32_t)p[1] << 16) |
           ((uint32_t)p[2] << 8) |
           (uint32_t)p[3];
}

/* Only the fixed PVD fields are needed; keep DOS stack usage small. */
static int verify_volume(cdimage_read_fn read_fn, void *ctx, uint32_t first,
                         uint32_t count, unsigned stride, unsigned payload)
{
    uint8_t d[132];
    uint32_t sector;
    uint32_t volume;
    for (sector = 16; sector < count && sector < 16U + 256U; ++sector) {
        uint64_t offset = (uint64_t)(first + sector) * stride + payload;
        if (read_fn(ctx, offset, d, sizeof(d)) != 0) {
            return CDIMAGE_ERR_IO;
        }
        if (memcmp(d + 1, "CD001", 5) != 0 || d[6] != 1U || d[0] == 255U) {
            return CDIMAGE_ERR_BAD_PVD;
        }
        if (d[0] != 1U) {
            continue;
        }
        volume = read_le32(d + 80);
        if (volume == 0 || volume != read_be32(d + 84) ||
            d[128] != 0 || d[129] != 8 || d[130] != 8 || d[131] != 0) {
            return CDIMAGE_ERR_BAD_PVD;
        }
        return volume <= count ? CDIMAGE_OK : CDIMAGE_ERR_TRUNCATED;
    }
    return count <= 16U ? CDIMAGE_ERR_TRUNCATED : CDIMAGE_ERR_BAD_PVD;
}

int cdimage_open_iso(struct cdimage_disc *disc,
                     uint64_t image_bytes,
                     cdimage_read_fn read_fn,
                     void *read_ctx)
{
    uint64_t sectors64;
    int rc;

    if (!disc) {
        return CDIMAGE_ERR_ARG;
    }
    memset(disc, 0, sizeof(*disc));
    if (!read_fn) {
        return CDIMAGE_ERR_ARG;
    }

    if (image_bytes == 0 || (image_bytes % CDIMAGE_ISO_SECTOR_SIZE) != 0) {
        return CDIMAGE_ERR_ALIGNMENT;
    }
    sectors64 = image_bytes / CDIMAGE_ISO_SECTOR_SIZE;
    if (sectors64 <= 16ULL) {
        return CDIMAGE_ERR_TRUNCATED;
    }
    if (sectors64 > (uint64_t)CDIMAGE_MAX_LBA) {
        return CDIMAGE_ERR_BOUNDS;
    }

    rc = verify_volume(read_fn, read_ctx, 0, (uint32_t)sectors64,
                       CDIMAGE_ISO_SECTOR_SIZE, 0);
    if (rc != CDIMAGE_OK) {
        return rc;
    }

    disc->kind = CDIMAGE_KIND_ISO;
    disc->capabilities = CDIMAGE_CAP_DATA;
    disc->first_track = 1;
    disc->last_track = 1;
    disc->track_count = 1;
    disc->sector_size = CDIMAGE_ISO_SECTOR_SIZE;
    disc->lead_out_lba = (uint32_t)sectors64;
    disc->image_bytes = image_bytes;

    disc->tracks[0].number = 1;
    disc->tracks[0].type = CDIMAGE_TRACK_DATA_2048;
    disc->tracks[0].has_index00 = 0;
    disc->tracks[0].control_adr = 0x41U;
    disc->tracks[0].index00_lba = 0;
    disc->tracks[0].index01_lba = 0;
    disc->tracks[0].end_lba = disc->lead_out_lba;
    return CDIMAGE_OK;
}

/* Extract next token (quoted or unquoted) from *cursor. Returns 1 if found. */
static int next_token(const char **cursor, char *out, size_t out_cap)
{
    const char *p = *cursor;
    size_t len = 0;

    while (*p == ' ' || *p == '\t') {
        ++p;
    }
    if (*p == '\0') {
        *cursor = p;
        return 0;
    }
    if (*p == '"') {
        ++p;
        while (*p != '\0' && *p != '"') {
            if (len + 1 >= out_cap) {
                return -1;
            }
            out[len++] = *p++;
        }
        if (*p != '"') {
            return -1;
        }
        ++p;
    } else {
        while (*p != '\0' && *p != ' ' && *p != '\t') {
            if (len + 1 >= out_cap) {
                return -1;
            }
            out[len++] = *p++;
        }
    }
    out[len] = '\0';
    *cursor = p;
    return 1;
}

static int parse_cue(struct cdimage_disc *disc,
                     const char *cue_text,
                     size_t cue_len,
                     uint64_t bin_bytes,
                     cdimage_read_fn read_fn,
                     void *read_ctx)
{
    size_t pos = 0;
    int file_seen = 0;
    int cur_track = -1;
    uint8_t seen_index01[CDIMAGE_MAX_TRACKS];
    uint64_t sectors64;
    unsigned i;

    if (!disc || !cue_text || cue_len == 0) {
        return CDIMAGE_ERR_ARG;
    }
    memset(seen_index01, 0, sizeof(seen_index01));

    if (bin_bytes == 0 || (bin_bytes % CDIMAGE_RAW_SECTOR_SIZE) != 0) {
        return CDIMAGE_ERR_ALIGNMENT;
    }
    sectors64 = bin_bytes / CDIMAGE_RAW_SECTOR_SIZE;
    if (sectors64 > (uint64_t)CDIMAGE_MAX_LBA) {
        return CDIMAGE_ERR_BOUNDS;
    }

    while (pos < cue_len) {
        char line[256];
        size_t llen = 0;
        const char *p;
        char cmd[32];
        int tok_rc;

        while (pos < cue_len && cue_text[pos] != '\n' && cue_text[pos] != '\r') {
            if (llen + 1 >= sizeof(line) || cue_text[pos] == 0) {
                return CDIMAGE_ERR_SYNTAX;
            }
            line[llen++] = cue_text[pos++];
        }
        while (pos < cue_len && (cue_text[pos] == '\r' || cue_text[pos] == '\n')) {
            ++pos;
        }
        line[llen] = '\0';

        p = line;
        tok_rc = next_token(&p, cmd, sizeof(cmd));
        if (tok_rc < 0) {
            return CDIMAGE_ERR_SYNTAX;
        }
        if (tok_rc == 0) {
            continue;
        }

        if (str_ieq(cmd, "REM") || str_ieq(cmd, "CATALOG") ||
            str_ieq(cmd, "TITLE") || str_ieq(cmd, "PERFORMER") ||
            str_ieq(cmd, "SONGWRITER") || str_ieq(cmd, "ISRC") ||
            str_ieq(cmd, "FLAGS")) {
            continue;
        }

        if (str_ieq(cmd, "FILE")) {
            char fname[CDIMAGE_MAX_FILENAME];
            char ftype[32];
            char extra[8];
            if (file_seen) {
                return CDIMAGE_ERR_MULTIFILE;
            }
            if (next_token(&p, fname, sizeof(fname)) != 1 ||
                next_token(&p, ftype, sizeof(ftype)) != 1 ||
                next_token(&p, extra, sizeof(extra)) != 0) {
                return CDIMAGE_ERR_SYNTAX;
            }
            if (!str_ieq(ftype, "BINARY")) {
                return CDIMAGE_ERR_UNSUPPORTED;
            }
            memcpy(disc->bin_filename, fname, strlen(fname) + 1);
            file_seen = 1;
            continue;
        }

        if (str_ieq(cmd, "TRACK")) {
            char num_tok[16];
            char mode_tok[32];
            char extra[8];
            uint8_t tnum = 0;
            struct cdimage_track *tr;

            if (!file_seen) {
                return CDIMAGE_ERR_SYNTAX;
            }
            if (next_token(&p, num_tok, sizeof(num_tok)) != 1 ||
                next_token(&p, mode_tok, sizeof(mode_tok)) != 1 ||
                next_token(&p, extra, sizeof(extra)) != 0) {
                return CDIMAGE_ERR_SYNTAX;
            }
            if (!parse_u8_dec(num_tok, strlen(num_tok), &tnum) ||
                tnum < 1U || tnum > CDIMAGE_MAX_TRACKS) {
                return CDIMAGE_ERR_TRACK_ORDER;
            }
            if (disc->track_count >= CDIMAGE_MAX_TRACKS) {
                return CDIMAGE_ERR_BOUNDS;
            }
            if (cur_track >= 0) {
                if (!seen_index01[cur_track]) {
                    return CDIMAGE_ERR_INDEX_ORDER;
                }
                if (tnum != (uint8_t)(disc->tracks[cur_track].number + 1U)) {
                    return CDIMAGE_ERR_TRACK_ORDER;
                }
            } else {
                disc->first_track = tnum;
            }

            cur_track = (int)disc->track_count;
            tr = &disc->tracks[cur_track];
            memset(tr, 0, sizeof(*tr));
            tr->number = tnum;

            if (str_ieq(mode_tok, "MODE1/2352")) {
                tr->type = CDIMAGE_TRACK_MODE1_2352;
                tr->control_adr = 0x41U;
                disc->capabilities |= CDIMAGE_CAP_DATA;
            } else if (str_ieq(mode_tok, "AUDIO")) {
                tr->type = CDIMAGE_TRACK_AUDIO;
                tr->control_adr = 0x01U;
                disc->capabilities |= CDIMAGE_CAP_AUDIO;
            } else {
                return CDIMAGE_ERR_UNSUPPORTED;
            }

            disc->last_track = tnum;
            disc->track_count++;
            continue;
        }

        if (str_ieq(cmd, "INDEX")) {
            char idx_tok[16];
            char msf_tok[32];
            char extra[8];
            uint8_t idx = 0;
            uint32_t lba = 0;
            struct cdimage_track *tr;
            int rc;

            if (cur_track < 0) {
                return CDIMAGE_ERR_SYNTAX;
            }
            if (next_token(&p, idx_tok, sizeof(idx_tok)) != 1 ||
                next_token(&p, msf_tok, sizeof(msf_tok)) != 1 ||
                next_token(&p, extra, sizeof(extra)) != 0) {
                return CDIMAGE_ERR_SYNTAX;
            }
            if (!parse_u8_dec(idx_tok, strlen(idx_tok), &idx)) {
                return CDIMAGE_ERR_SYNTAX;
            }
            rc = parse_cue_msf_to_file_lba(msf_tok, &lba);
            if (rc != CDIMAGE_OK) {
                return rc;
            }
            if ((uint64_t)lba >= sectors64) {
                return CDIMAGE_ERR_TRUNCATED;
            }

            tr = &disc->tracks[cur_track];
            if (idx == 0U) {
                if (tr->has_index00 || seen_index01[cur_track]) {
                    return CDIMAGE_ERR_INDEX_ORDER;
                }
                if (cur_track > 0 && lba <= disc->tracks[cur_track - 1].index01_lba) {
                    return CDIMAGE_ERR_INDEX_ORDER;
                }
                tr->has_index00 = 1;
                tr->index00_lba = lba;
            } else if (idx == 1U) {
                if (seen_index01[cur_track]) {
                    return CDIMAGE_ERR_INDEX_ORDER;
                }
                if (tr->has_index00) {
                    if (lba < tr->index00_lba) {
                        return CDIMAGE_ERR_INDEX_ORDER;
                    }
                } else {
                    if (cur_track > 0 && lba <= disc->tracks[cur_track - 1].index01_lba) {
                        return CDIMAGE_ERR_INDEX_ORDER;
                    }
                    tr->index00_lba = lba;
                }
                tr->index01_lba = lba;
                seen_index01[cur_track] = 1;
            } else {
                /* Sub-indices >= 02 are not supported in milestone 1; reject explicitly. */
                return CDIMAGE_ERR_UNSUPPORTED;
            }
            continue;
        }

        if (str_ieq(cmd, "PREGAP") || str_ieq(cmd, "POSTGAP")) {
            /* Synthesized silence gaps change file-offset math; reject explicitly. */
            return CDIMAGE_ERR_UNSUPPORTED;
        }

        /* Never silently ignore unknown CUE directives. */
        return CDIMAGE_ERR_UNSUPPORTED;
    }

    if (!file_seen || disc->track_count == 0 || !seen_index01[disc->track_count - 1]) {
        return CDIMAGE_ERR_SYNTAX;
    }

    disc->sector_size = CDIMAGE_RAW_SECTOR_SIZE;
    disc->lead_out_lba = (uint32_t)sectors64;
    disc->image_bytes = bin_bytes;

    for (i = 0; i < disc->track_count; ++i) {
        uint32_t end = (i + 1U < disc->track_count)
                           ? disc->tracks[i + 1U].index00_lba
                           : disc->lead_out_lba;
        if (end <= disc->tracks[i].index01_lba) {
            return CDIMAGE_ERR_INDEX_ORDER;
        }
        disc->tracks[i].end_lba = end;
    }

    if (read_fn && disc->tracks[0].type == CDIMAGE_TRACK_MODE1_2352) {
        uint32_t first = disc->tracks[0].index01_lba;
        int rc = verify_volume(read_fn, read_ctx, first,
                               disc->tracks[0].end_lba - first,
                               CDIMAGE_RAW_SECTOR_SIZE, CDIMAGE_MODE1_DATA_OFFSET);
        if (rc != CDIMAGE_OK) {
            return rc;
        }
    }

    disc->kind = CDIMAGE_KIND_BIN_CUE;
    return CDIMAGE_OK;
}

int cdimage_open_cue(struct cdimage_disc *disc, const char *cue_text,
                     size_t cue_len, uint64_t bin_bytes,
                     cdimage_read_fn read_fn, void *read_ctx)
{
    int rc;
    if (!disc) {
        return CDIMAGE_ERR_ARG;
    }
    memset(disc, 0, sizeof(*disc));
    rc = parse_cue(disc, cue_text, cue_len, bin_bytes, read_fn, read_ctx);
    if (rc != CDIMAGE_OK) {
        memset(disc, 0, sizeof(*disc));
    }
    return rc;
}

const struct cdimage_track *cdimage_find_track(const struct cdimage_disc *disc,
                                               uint32_t lba)
{
    unsigned i;
    if (!disc || disc->kind == CDIMAGE_KIND_NONE ||
        disc->track_count > CDIMAGE_MAX_TRACKS || lba >= disc->lead_out_lba) {
        return NULL;
    }
    for (i = 0; i < disc->track_count; ++i) {
        if (lba >= disc->tracks[i].index00_lba && lba < disc->tracks[i].end_lba) {
            return &disc->tracks[i];
        }
    }
    return NULL;
}

int cdimage_read_data_sector(const struct cdimage_disc *disc,
                             cdimage_read_fn read_fn,
                             void *read_ctx,
                             uint32_t lba,
                             uint8_t out_2048[CDIMAGE_ISO_SECTOR_SIZE])
{
    const struct cdimage_track *tr;
    uint64_t offset;
    int rc;

    if (!disc || !read_fn || !out_2048) {
        return CDIMAGE_ERR_ARG;
    }
    tr = cdimage_find_track(disc, lba);
    if (!tr) {
        return CDIMAGE_ERR_BOUNDS;
    }
    if (tr->type == CDIMAGE_TRACK_DATA_2048) {
        offset = (uint64_t)lba * CDIMAGE_ISO_SECTOR_SIZE;
    } else if (tr->type == CDIMAGE_TRACK_MODE1_2352) {
        if (lba < tr->index01_lba) {
            return CDIMAGE_ERR_BOUNDS;
        }
        offset = (uint64_t)lba * CDIMAGE_RAW_SECTOR_SIZE + CDIMAGE_MODE1_DATA_OFFSET;
    } else {
        return CDIMAGE_ERR_NOT_DATA;
    }

    if (offset + CDIMAGE_ISO_SECTOR_SIZE > disc->image_bytes) {
        return CDIMAGE_ERR_TRUNCATED;
    }
    rc = read_fn(read_ctx, offset, out_2048, CDIMAGE_ISO_SECTOR_SIZE);
    return rc == 0 ? CDIMAGE_OK : CDIMAGE_ERR_IO;
}

int cdimage_validate_audio_range(const struct cdimage_disc *disc,
                                 uint32_t start_lba,
                                 uint32_t sector_count)
{
    uint32_t end_lba;
    uint32_t cur;
    if (!disc) {
        return CDIMAGE_ERR_ARG;
    }
    if (disc->kind == CDIMAGE_KIND_NONE ||
        (disc->capabilities & CDIMAGE_CAP_AUDIO) == 0U) {
        return CDIMAGE_ERR_NOT_AUDIO;
    }
    if (sector_count == 0U) {
        return CDIMAGE_ERR_BOUNDS;
    }
    if (start_lba >= disc->lead_out_lba ||
        sector_count > disc->lead_out_lba - start_lba) {
        return CDIMAGE_ERR_BOUNDS;
    }
    end_lba = start_lba + sector_count;
    cur = start_lba;
    while (cur < end_lba) {
        const struct cdimage_track *tr = cdimage_find_track(disc, cur);
        if (!tr) {
            return CDIMAGE_ERR_BOUNDS;
        }
        if (tr->type != CDIMAGE_TRACK_AUDIO) {
            return CDIMAGE_ERR_NOT_AUDIO;
        }
        cur = tr->end_lba;
    }
    return CDIMAGE_OK;
}

int cdimage_read_audio_sector(const struct cdimage_disc *disc,
                              cdimage_read_fn read_fn,
                              void *read_ctx,
                              uint32_t lba,
                              uint8_t out_2352[CDIMAGE_RAW_SECTOR_SIZE])
{
    const struct cdimage_track *tr;
    uint64_t offset;
    int rc;

    if (!disc || !read_fn || !out_2352) {
        return CDIMAGE_ERR_ARG;
    }
    tr = cdimage_find_track(disc, lba);
    if (!tr) {
        return CDIMAGE_ERR_BOUNDS;
    }
    if (tr->type != CDIMAGE_TRACK_AUDIO) {
        return CDIMAGE_ERR_NOT_AUDIO;
    }
    offset = (uint64_t)lba * CDIMAGE_RAW_SECTOR_SIZE;
    if (offset + CDIMAGE_RAW_SECTOR_SIZE > disc->image_bytes) {
        return CDIMAGE_ERR_TRUNCATED;
    }
    rc = read_fn(read_ctx, offset, out_2352, CDIMAGE_RAW_SECTOR_SIZE);
    return rc == 0 ? CDIMAGE_OK : CDIMAGE_ERR_IO;
}
