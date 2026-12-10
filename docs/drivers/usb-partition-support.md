# USB storage: partitioning and filesystems

USB mass storage delivers sectors. Partition discovery identifies a bounded
volume, and the filesystem module validates and reads that volume. Partition
style is not a filesystem. For example, Ventoy may have an MBR or GPT disk with
an NTFS data partition and a separate small FAT EFI partition.

## Initial scope

- Keep the native USB test read-only and leave existing boot profiles untouched.
- Reuse the NTFS reader on the known 512-byte MBR/NTFS Ventoy stick. A hardware
  pass needs a known file read back exactly plus working mouse input in one boot.
- The shared GPT reader accepts a protective MBR and a valid primary GPT 1.0
  header and standard 128-entry, 128-byte array as defined by the
  [UEFI partition table specification](https://uefi.org/specs/UEFI/2.11/05_GUID_Partition_Table_Format.html).
  It verifies both checksums and refuses hybrid layouts, out-of-range entries,
  and overlaps. NTFS mounts a verified Microsoft Basic Data volume only if its
  NTFS metadata fits the partition. No backup recovery or on-disk repairs.
- This stage requires 512-byte logical sectors and 32-bit sector addressing.
  Larger capacities, 4Kn, and nonstandard GPT table geometry are not covered.

## Remaining compatibility work

Connect FAT12/16/32 and, separately, exFAT to the same verified partition
discovery. Test each filesystem on MBR and GPT, plus unpartitioned media where
appropriate. Cover multi-partition selection explicitly, including Ventoy's EFI
partition, and report unsupported layouts rather than mounting the wrong
volume. 4Kn, larger drives, safe writes and hot-plug are separate changes.
