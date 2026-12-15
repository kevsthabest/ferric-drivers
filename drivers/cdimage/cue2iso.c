/* SPDX-License-Identifier: GPL-2.0-only */
/* Foreground converter: never hooks DOS or claims an audio device. */
#include "cdimage.h"
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#ifdef __WATCOMC__
#include <io.h>
#else
#include <unistd.h>
#endif

#ifndef O_BINARY
#define O_BINARY 0
#endif

#define CUE_LIMIT 32768U
static char cue[CUE_LIMIT + 1U];
static struct cdimage_disc disc;
static uint8_t sector[CDIMAGE_ISO_SECTOR_SIZE];

static int read_at(void *ctx, uint64_t at, void *buffer, size_t len)
{
    FILE *f = (FILE *)ctx;
    if (at > (uint64_t)LONG_MAX || fseek(f, (long)at, SEEK_SET) != 0) {
        return -1;
    }
    return fread(buffer, 1, len, f) == len ? 0 : -1;
}

static const char *basename_only(const char *p)
{
    const char *base = p;
    for (; *p; ++p) {
        if (*p == '/' || *p == '\\' || *p == ':') {
            base = p + 1;
        }
    }
    return base;
}

static unsigned char fold_ascii(unsigned char ch)
{
    if (ch >= 'a' && ch <= 'z') {
        return (unsigned char)(ch - 'a' + 'A');
    }
    return ch;
}

static int same_name(const char *a, const char *b)
{
    if (!*a || !*b) {
        return 0;
    }
    while (*a && fold_ascii((unsigned char)*a) == fold_ascii((unsigned char)*b)) {
        ++a;
        ++b;
    }
    return *a == 0 && *b == 0;
}

int main(int argc, char **argv)
{
    FILE *f;
    size_t len;
    int rc;
    int fd;
    long bytes;
    uint32_t at;
    const struct cdimage_track *data;
    if (argc != 4) {
        fputs("Usage: CUE2ISO game.cue game.bin new.iso\n"
              "Exports the first MODE1/2352 data track only (no CD music).\n", stderr);
        return 2;
    }
    f = fopen(argv[1], "rb");
    if (!f) {
        fputs("Cannot open CUE.\n", stderr);
        return 1;
    }
    len = fread(cue, 1, sizeof(cue), f);
    rc = ferror(f);
    fclose(f);
    if (rc || len > CUE_LIMIT) {
        fputs("Unreadable CUE or exceeds 32 KiB.\n", stderr);
        return 1;
    }
    f = fopen(argv[2], "rb");
    if (!f) {
        fputs("Cannot open BIN.\n", stderr);
        return 1;
    }
    if (fseek(f, 0L, SEEK_END) != 0 || (bytes = ftell(f)) < 0) {
        fputs("Cannot determine BIN size.\n", stderr);
        fclose(f);
        return 1;
    }
    rc = cdimage_open_cue(&disc, cue, len, (uint64_t)bytes, read_at, f);
    if (rc != CDIMAGE_OK) {
        fprintf(stderr, "BIN/CUE rejected (%d).\n", rc);
        fclose(f);
        return 1;
    }
    /* Don't open a pathname supplied by the CUE. The caller selects the BIN. */
    if (!same_name(basename_only(disc.bin_filename), basename_only(argv[2]))) {
        fputs("The selected BIN name does not match the CUE.\n", stderr);
        fclose(f);
        return 1;
    }
    data = &disc.tracks[0];
    if (data->type != CDIMAGE_TRACK_MODE1_2352) {
        fputs("There is no first-track MODE1/2352 data volume to export.\n", stderr);
        fclose(f);
        return 1;
    }
    fd = open(argv[3], O_WRONLY | O_CREAT | O_EXCL | O_BINARY, 0600);
    if (fd < 0) {
        fputs("Cannot create the ISO (existing files are never overwritten).\n", stderr);
        fclose(f);
        return 1;
    }
    rc = 0;
    for (at = data->index01_lba; at < data->end_lba; ++at) {
        if (cdimage_read_data_sector(&disc, read_at, f, at, sector) != CDIMAGE_OK ||
            write(fd, sector, sizeof(sector)) != (int)sizeof(sector)) {
            rc = 1;
            break;
        }
    }
    if (close(fd) != 0) {
        rc = 1;
    }
    fclose(f);
    if (rc) {
        if (remove(argv[3]) != 0) {
            fputs("Export failed; remove the partial ISO before trying again.\n", stderr);
        } else {
            fputs("Export failed; partial ISO removed.\n", stderr);
        }
        return 1;
    }
    puts("Data-only ISO created. Keep the BIN/CUE for CD music.");
    return 0;
}
