# Common DOS mount command (review candidate)

In a separate reviewed FreeDOS 2046 FAT32 boot, initialize the guarded
standalone NECFAT provider and load NTFSRED and EXFATRO. With the matching
NREDIR, EREDIR, NECFAT.SYS and DEVLOAD binaries in the current directory,
`USBMOUNT C: 1` requests partition slot 1 for a free C: drive. The command
checks the complete table, uses the selected VBR to route to FAT, exFAT
or NTFS, and passes the exact slot forward. It will not mount an EFI slot,
fall back to another partition or silently move to another drive letter.
On FAT, it checks the actual drive number DEVLOAD gave the driver.

Separate letters may coexist on one attached 512-byte-sector stick. The
first case uses FAT, exFAT and NTFS on slots 1, 2 and 4, at C:, D: and E:.
All are read-only in the native package. Individual FAT mounts reserve
their own validated unit; the existing all-FAT DEVLOAD flow is still
available as an alternative if no units are already assigned. NTFS and
exFAT retain one letter each with DOS 8.3 names and a 32-bit file size
limit. Leave existing boot profiles and writable integrated exFAT
untouched. No hot plug; boot exit is by power-off.

## Write qualification, not a native writable package

The separate USBFRW/FATRW mode is QEMU-only, never built into the native
NEC provider and never included in the review ZIP. This mode uses the
already existing SCSI write and flush routines, only for validated FAT
units with a separate binding check; it does not expose DOS raw device
writes or modify the NTFS/exFAT redirectors. It checks ordinary DOS
create/write/readback on a private copy of each fixture, then verifies
that only sectors inside the FAT partition changed. The original
fixtures, MBR/GPT metadata and neighbouring filesystems must match
byte-for-byte. Tests cover FAT12, FAT16 and FAT32.

Ordinary output is covered; write-with-verify is intentionally refused
in this experimental mode. Native FAT writes and standalone exFAT
writes still require independent review and additional qualification.
NTFS remains read-only; this implementation has no NTFS journal writer.
