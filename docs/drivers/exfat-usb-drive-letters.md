# Standalone read-only exFAT drive letter

`EXFATRO.JLM` and `EREDIR.COM` form an opt-in pair on the standalone
NECBLK provider. In a reviewed isolated boot with that provider active,
`EREDIR E: 4` selects actual partition-table slot 4 and requests an
unused DOS drive letter. Both MBR and GPT data slots are validated before
mount, and a missing slot or wrong filesystem never falls back to a
different partition. The example is not a request to alter the boot menu.

The module reuses the reviewed FreeDOS DOS-hook/request path and links
the pure read-only exFAT parser, not the writable exFAT crate or a
block output service. Reads return zeros after exFAT ValidDataLength,
even if those sectors contain stale data. Existing `XREDIR.COM` and
writable `EXFAT.JLM` are unchanged. Do not load EXFATRO together with
writable EXFAT: both own FD02. Legacy XREDIR cannot bind EXFATRO; the new
pair uses a separate attach marker. NTFS owns FD03 separately; this work
does not certify simultaneous mounts or provide a unified mount command.

As with NREDIR, this candidate uses the FreeDOS kernel 2046 FAT32
conventional-memory layout, exposes ordinary DOS 8.3 names, requires
512-byte sectors, and retains the resident mount until power-off.
No hot-plug, writes, unmount, long-filename APIs, or >4 GiB DOS files.

The FreeDOS matrix uses controlled MBR/GPT exFAT images, validates
`DIR`, `TYPE`, and byte-exact `COPY` on the mounted letter, checks the
zero-filled file tail, refuses missing and occupied slots and write/create
requests, and rehashes the USB image. CI and the QEMU fixture are not a
positive hardware result.
