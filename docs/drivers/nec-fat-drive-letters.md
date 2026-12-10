# Standalone NEC FAT drive letters (review candidate)

`NECFAT.JLM`, `NECFAT.COM` and `NECFAT.SYS` are an opt-in set for
the primary NEC controller on the DynaBook. The existing takeover checks,
firmware release, broker and retained resources apply. Do not replace an
existing boot, mix providers in the same boot, change Option 1, or run this
on hardware before the exact candidate is reviewed.

After resident provider initialization, an isolated FreeDOS boot can load
the block device after CONFIG.SYS via [DEVLOAD](https://github.com/FDOS/devload/blob/7f1f0877972dea3ec1d8b6d9d3473e46cba44608/devload.txt).
Use its normal conventional-memory load (not /H), set LASTDRIVE high enough
before boot, and verify the actual assigned letters rather than assuming
the requested start letter was free. The boot must have neither another
USB driver nor an INT 33h owner. Keep the attached drive and USB mouse
unchanged for the entire session; power-off exits the retained boot.

The driver advertises only FAT12/16/32 partitions selected by the validated
MBR/GPT data-slot scan (up to four, stable on-disk order). It publishes no
placeholder letters. It bounds a whole DOS transfer, reads only within
the corresponding filesystem extent, stops on the first sector error,
and rejects output, output-with-verify and unsupported IOCTLs. A media
change or transport read failure retires the pinned map; it never binds an
old letter to a new disk. Do not hot-plug, write to, or reformat the stick.

The review matrix covers two different files with the same path on two
letters (FAT16 and FAT32), both MBR and GPT, an absolute-write refusal
using the original sector as its buffer, and unchanged fixture hashes.
The scripted request-packet tests also exercise missing capability,
over-bound reads, conventional-memory bounds and partial read errors.

NTFS and exFAT are not assigned letters by this driver. They need a
separate read-only filesystem redirector. FAT mount support for an
unpartitioned superfloppy, MBR logical partitions, 4K logical sectors,
and media over the 32-bit LBA limit is outside this review candidate.
