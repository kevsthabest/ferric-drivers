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

### Fixed exFAT writer rehearsal (QEMU only)

The emulator writer build (mode 14, not part of the native package)
also has a fixed test operation with just one eligible slot. On the
generated mixed fixtures it creates `NEW.BIN` on slot 2, after checking
the exFAT boot sectors, geometry, seed file and media generation. There
is no caller-selected name, payload, or sector range. After the first
possible mutation it never retries in that boot. It flushes the dirty
flag, flushes data and allocation before publishing the nonempty
stream, flushes the directory update, then clears the dirty flag and
flushes again. A failure is not reported as a successful create.
A partial write or interrupted operation may require filesystem repair;
this rehearsal is not a guarantee of atomicity on physical hardware.

The MBR and GPT legs mount the result using the unchanged read-only
redirector. A FreeDOS `COPY` of the new 1,301-byte file and existing
seed must match byte-for-byte. Wrong slot and repeat calls must refuse,
and ordinary DOS writes via the redirector must still refuse. QEMU
writes only a temporary copy; the harness checks the original image,
both boot sectors, persisted payload, and every sector outside the
selected exFAT partition. This tests an exFAT write through emulated
OHCI hardware, not a writable DOS drive letter, native storage,
journaled NTFS writes, or the existing integrated exFAT setup.
