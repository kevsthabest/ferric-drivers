/* SPDX-License-Identifier: GPL-2.0-only
 * Host unit and negative tests for read-only ISO and single-BIN mixed-mode CUE.
 */
#include "cdimage.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct mem_image {
    const uint8_t *data;
    size_t size;
};

static int mem_read(void *ctx, uint64_t offset, void *buf, size_t len)
{
    const struct mem_image *m = (const struct mem_image *)ctx;
    if (offset > m->size || len > m->size - (size_t)offset) {
        return -1;
    }
    memcpy(buf, m->data + (size_t)offset, len);
    return 0;
}

static uint32_t fnv1a(const uint8_t *buf, size_t len)
{
    uint32_t h = 2166136261UL;
    size_t i;
    for (i = 0; i < len; ++i) {
        h ^= buf[i];
        h *= 16777619UL;
    }
    return h;
}

static void write_pvd(uint8_t pvd[CDIMAGE_ISO_SECTOR_SIZE], uint32_t vol_sectors)
{
    memset(pvd, 0, CDIMAGE_ISO_SECTOR_SIZE);
    pvd[0] = 0x01U;
    memcpy(&pvd[1], "CD001", 5);
    pvd[6] = 0x01U;
    pvd[80] = (uint8_t)(vol_sectors & 0xffU);
    pvd[81] = (uint8_t)((vol_sectors >> 8) & 0xffU);
    pvd[82] = (uint8_t)((vol_sectors >> 16) & 0xffU);
    pvd[83] = (uint8_t)((vol_sectors >> 24) & 0xffU);
    pvd[84] = pvd[83];
    pvd[85] = pvd[82];
    pvd[86] = pvd[81];
    pvd[87] = pvd[80];
    pvd[129] = 8;
    pvd[130] = 8;
}

static void test_msf_conversions(void)
{
    struct cdimage_msf msf;
    uint32_t lba = 0;

    assert(cdimage_lba_to_msf(0, &msf) == CDIMAGE_OK);
    assert(msf.minute == 0 && msf.second == 2 && msf.frame == 0);
    assert(cdimage_msf_to_lba(0, 2, 0, &lba) == CDIMAGE_OK && lba == 0);

    assert(cdimage_lba_to_msf(150, &msf) == CDIMAGE_OK);
    assert(msf.minute == 0 && msf.second == 4 && msf.frame == 0);
    assert(cdimage_msf_to_lba(0, 4, 0, &lba) == CDIMAGE_OK && lba == 150);

    /* Lead-in MSF (< 00:02:00) and invalid ranges must be rejected. */
    assert(cdimage_msf_to_lba(0, 1, 74, &lba) == CDIMAGE_ERR_BOUNDS);
    assert(cdimage_msf_to_lba(0, 60, 0, &lba) == CDIMAGE_ERR_BOUNDS);
    assert(cdimage_msf_to_lba(0, 2, 75, &lba) == CDIMAGE_ERR_BOUNDS);
    assert(cdimage_lba_to_msf(CDIMAGE_MAX_LBA + 1UL, &msf) == CDIMAGE_ERR_BOUNDS);
}

static void test_iso_fixture_and_negatives(void)
{
    const uint32_t sectors = 24;
    uint8_t *iso = (uint8_t *)calloc(sectors, CDIMAGE_ISO_SECTOR_SIZE);
    struct mem_image mem;
    struct cdimage_disc disc;
    uint8_t out[CDIMAGE_ISO_SECTOR_SIZE];
    uint8_t audio_out[CDIMAGE_RAW_SECTOR_SIZE];
    uint32_t expected_hash;
    size_t i;

    assert(iso != NULL);
    write_pvd(iso + 16U * CDIMAGE_ISO_SECTOR_SIZE, sectors);
    for (i = 0; i < CDIMAGE_ISO_SECTOR_SIZE; ++i) {
        iso[20U * CDIMAGE_ISO_SECTOR_SIZE + i] = (uint8_t)((i * 37U + 11U) & 0xffU);
    }
    expected_hash = fnv1a(iso + 20U * CDIMAGE_ISO_SECTOR_SIZE, CDIMAGE_ISO_SECTOR_SIZE);

    mem.data = iso;
    mem.size = (size_t)sectors * CDIMAGE_ISO_SECTOR_SIZE;

    assert(cdimage_open_iso(&disc, mem.size, mem_read, &mem) == CDIMAGE_OK);
    assert(disc.kind == CDIMAGE_KIND_ISO);
    assert(disc.capabilities == CDIMAGE_CAP_DATA);
    assert(disc.track_count == 1 && disc.lead_out_lba == sectors);

    assert(cdimage_read_data_sector(&disc, mem_read, &mem, 20, out) == CDIMAGE_OK);
    assert(fnv1a(out, sizeof(out)) == expected_hash);

    /* Data-only ISO must refuse CD-DA ranges and audio reads (no phantom audio track). */
    assert(cdimage_validate_audio_range(&disc, 0, 1) == CDIMAGE_ERR_NOT_AUDIO);
    assert(cdimage_read_audio_sector(&disc, mem_read, &mem, 0, audio_out) == CDIMAGE_ERR_NOT_AUDIO);
    assert(cdimage_read_data_sector(&disc, mem_read, &mem, sectors, out) == CDIMAGE_ERR_BOUNDS);

    /* Negative: non-2048-aligned, too small, truncated PVD volume size, corrupt signature. */
    assert(cdimage_open_iso(&disc, mem.size - 1, mem_read, &mem) == CDIMAGE_ERR_ALIGNMENT);
    assert(cdimage_open_iso(&disc, 16U * CDIMAGE_ISO_SECTOR_SIZE, mem_read, &mem) == CDIMAGE_ERR_TRUNCATED);
    write_pvd(iso + 16U * CDIMAGE_ISO_SECTOR_SIZE, sectors + 1);
    assert(cdimage_open_iso(&disc, mem.size, mem_read, &mem) == CDIMAGE_ERR_TRUNCATED);
    iso[16U * CDIMAGE_ISO_SECTOR_SIZE + 1] = 'X';
    assert(cdimage_open_iso(&disc, mem.size, mem_read, &mem) == CDIMAGE_ERR_BAD_PVD);

    write_pvd(iso + 16U * CDIMAGE_ISO_SECTOR_SIZE, sectors);
    iso[16U * CDIMAGE_ISO_SECTOR_SIZE] = 0; /* boot record before primary */
    write_pvd(iso + 17U * CDIMAGE_ISO_SECTOR_SIZE, sectors);
    assert(cdimage_open_iso(&disc, mem.size, mem_read, &mem) == CDIMAGE_OK);
    iso[16U * CDIMAGE_ISO_SECTOR_SIZE] = 255; /* terminator before primary */
    assert(cdimage_open_iso(&disc, mem.size, mem_read, &mem) == CDIMAGE_ERR_BAD_PVD);
    assert(disc.kind == CDIMAGE_KIND_NONE);
    assert(cdimage_open_iso(&disc, mem.size, NULL, &mem) == CDIMAGE_ERR_ARG);
    assert(disc.kind == CDIMAGE_KIND_NONE);
    free(iso);
}

static void test_mixed_mode_cue_and_negatives(void)
{
    /*
     * Track 01: MODE1/2352, LBA 0..24 (00:00:00 .. 00:00:24)
     * Track 02: AUDIO, INDEX 00 at 00:00:24 (LBA 24), INDEX 01 at 00:00:30 (LBA 30), end 50
     * Track 03: AUDIO, INDEX 01 at 00:00:50 (LBA 50), end 70
     */
    const uint32_t total_sectors = 70;
    const char *cue =
        "FILE \"GAME.BIN\" BINARY\r\n"
        "  TRACK 01 MODE1/2352\r\n"
        "    INDEX 01 00:00:00\r\n"
        "  TRACK 02 AUDIO\r\n"
        "    INDEX 00 00:00:24\r\n"
        "    INDEX 01 00:00:30\r\n"
        "  TRACK 03 AUDIO\r\n"
        "    INDEX 01 00:00:50\r\n";

    uint8_t *bin = (uint8_t *)calloc(total_sectors, CDIMAGE_RAW_SECTOR_SIZE);
    struct mem_image mem;
    struct cdimage_disc disc;
    uint8_t data_out[CDIMAGE_ISO_SECTOR_SIZE];
    uint8_t audio_out[CDIMAGE_RAW_SECTOR_SIZE];
    uint32_t expected_data_hash;
    uint32_t expected_audio_hash;
    size_t i;

    assert(bin != NULL);
    /* Write PVD at LBA 16 (+16 byte MODE1 header offset). */
    write_pvd(bin + 16U * CDIMAGE_RAW_SECTOR_SIZE + CDIMAGE_MODE1_DATA_OFFSET, 24);
    for (i = 0; i < CDIMAGE_ISO_SECTOR_SIZE; ++i) {
        bin[20U * CDIMAGE_RAW_SECTOR_SIZE + CDIMAGE_MODE1_DATA_OFFSET + i] = (uint8_t)(i ^ 0x5aU);
    }
    expected_data_hash = fnv1a(bin + 20U * CDIMAGE_RAW_SECTOR_SIZE + CDIMAGE_MODE1_DATA_OFFSET,
                               CDIMAGE_ISO_SECTOR_SIZE);

    for (i = 0; i < CDIMAGE_RAW_SECTOR_SIZE; ++i) {
        bin[35U * CDIMAGE_RAW_SECTOR_SIZE + i] = (uint8_t)((i * 13U + 7U) & 0xffU);
    }
    expected_audio_hash = fnv1a(bin + 35U * CDIMAGE_RAW_SECTOR_SIZE, CDIMAGE_RAW_SECTOR_SIZE);

    mem.data = bin;
    mem.size = (size_t)total_sectors * CDIMAGE_RAW_SECTOR_SIZE;

    assert(cdimage_open_cue(&disc, cue, strlen(cue), mem.size, mem_read, &mem) == CDIMAGE_OK);
    assert(disc.kind == CDIMAGE_KIND_BIN_CUE);
    assert(disc.capabilities == (CDIMAGE_CAP_DATA | CDIMAGE_CAP_AUDIO));
    assert(disc.track_count == 3 && disc.first_track == 1 && disc.last_track == 3);
    assert(disc.lead_out_lba == total_sectors);
    assert(disc.tracks[0].index01_lba == 0 && disc.tracks[0].end_lba == 24);
    assert(disc.tracks[1].has_index00 == 1 && disc.tracks[1].index00_lba == 24 &&
           disc.tracks[1].index01_lba == 30 && disc.tracks[1].end_lba == 50);
    assert(disc.tracks[2].index01_lba == 50 && disc.tracks[2].end_lba == 70);

    /* Data extraction checksum matches source. */
    assert(cdimage_read_data_sector(&disc, mem_read, &mem, 20, data_out) == CDIMAGE_OK);
    assert(fnv1a(data_out, sizeof(data_out)) == expected_data_hash);

    /* Audio sector read matches source and multi-track audio range passes. */
    assert(cdimage_validate_audio_range(&disc, 30, 40) == CDIMAGE_OK);
    assert(cdimage_read_audio_sector(&disc, mem_read, &mem, 35, audio_out) == CDIMAGE_OK);
    assert(fnv1a(audio_out, sizeof(audio_out)) == expected_audio_hash);

    /* Cross-type refusals: no cooked data read on audio track; no audio play on data track. */
    assert(cdimage_read_data_sector(&disc, mem_read, &mem, 30, data_out) == CDIMAGE_ERR_NOT_DATA);
    assert(cdimage_validate_audio_range(&disc, 0, 10) == CDIMAGE_ERR_NOT_AUDIO);
    assert(cdimage_validate_audio_range(&disc, 20, 20) == CDIMAGE_ERR_NOT_AUDIO);
    assert(cdimage_read_audio_sector(&disc, mem_read, &mem, 20, audio_out) == CDIMAGE_ERR_NOT_AUDIO);
    assert(cdimage_validate_audio_range(&disc, 50, 21) == CDIMAGE_ERR_BOUNDS);

    /* Negative: truncated BIN, non-2352-aligned BIN. */
    assert(cdimage_open_cue(&disc, cue, strlen(cue), mem.size - 1, mem_read, &mem) == CDIMAGE_ERR_ALIGNMENT);
    assert(cdimage_open_cue(&disc, cue, strlen(cue), 40U * CDIMAGE_RAW_SECTOR_SIZE, mem_read, &mem) == CDIMAGE_ERR_TRUNCATED);

    /* Negative: multi-file CUE, MODE2/2352, PREGAP, out-of-order tracks, INDEX 01 < INDEX 00. */
    {
        const char *multifile =
            "FILE \"T1.BIN\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
            "FILE \"T2.BIN\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";
        const char *mode2 =
            "FILE \"G.BIN\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
        const char *pregap =
            "FILE \"G.BIN\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
            "  TRACK 02 AUDIO\n    PREGAP 00:02:00\n    INDEX 01 00:00:30\n";
        const char *bad_order =
            "FILE \"G.BIN\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
            "  TRACK 03 AUDIO\n    INDEX 01 00:00:30\n";
        const char *bad_idx =
            "FILE \"G.BIN\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
            "  TRACK 02 AUDIO\n    INDEX 00 00:00:30\n    INDEX 01 00:00:25\n";

        assert(cdimage_open_cue(&disc, multifile, strlen(multifile), mem.size, NULL, NULL) == CDIMAGE_ERR_MULTIFILE);
        assert(cdimage_open_cue(&disc, mode2, strlen(mode2), mem.size, NULL, NULL) == CDIMAGE_ERR_UNSUPPORTED);
        assert(cdimage_open_cue(&disc, pregap, strlen(pregap), mem.size, NULL, NULL) == CDIMAGE_ERR_UNSUPPORTED);
        assert(cdimage_open_cue(&disc, bad_order, strlen(bad_order), mem.size, NULL, NULL) == CDIMAGE_ERR_TRACK_ORDER);
        assert(cdimage_open_cue(&disc, bad_idx, strlen(bad_idx), mem.size, NULL, NULL) == CDIMAGE_ERR_INDEX_ORDER);
    }

    {
        uint8_t *first = bin + 16U * CDIMAGE_RAW_SECTOR_SIZE + CDIMAGE_MODE1_DATA_OFFSET;
        uint8_t *next = first + CDIMAGE_RAW_SECTOR_SIZE;
        first[0] = 0;
        write_pvd(next, 24);
        assert(cdimage_open_cue(&disc, cue, strlen(cue), mem.size, mem_read, &mem) == CDIMAGE_OK);
        first[0] = 255;
        assert(cdimage_open_cue(&disc, cue, strlen(cue), mem.size, mem_read, &mem) == CDIMAGE_ERR_BAD_PVD);
        assert(disc.kind == CDIMAGE_KIND_NONE && disc.track_count == 0);
        assert(cdimage_read_data_sector(&disc, mem_read, &mem, 20, data_out) != CDIMAGE_OK);
        assert(cdimage_validate_audio_range(&disc, 30, 1) != CDIMAGE_OK);
        assert(cdimage_read_audio_sector(&disc, mem_read, &mem, 30, audio_out) != CDIMAGE_OK);
        /* A descriptor in the following audio pregap must not count. */
        {
            unsigned i;
            for (i = 16; i < 25; ++i) {
                uint8_t *d = bin + i * CDIMAGE_RAW_SECTOR_SIZE + CDIMAGE_MODE1_DATA_OFFSET;
                write_pvd(d, 24);
                d[0] = i < 24 ? 0 : 1;
            }
            assert(cdimage_open_cue(&disc, cue, strlen(cue), mem.size, mem_read, &mem) == CDIMAGE_ERR_BAD_PVD);
        }
    }
    free(bin);
}

int main(void)
{
    test_msf_conversions();
    test_iso_fixture_and_negatives();
    test_mixed_mode_cue_and_negatives();
    puts("cdimage ISO + single-BIN CUE parser: pass");
    return 0;
}
