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

## Multi-partition review candidate

The bounded volume layer uses the actual one-based slot number on disk,
not the order in which valid filesystem types were found. On the candidate
NTFSUSB/NTFSCHK pair, `NTFSCHK @4:PROBE.TXT` selects partition 4
explicitly; a missing, malformed, unsupported or non-NTFS slot does not
fall back to partition 1. `NTFSCHK PROBE.TXT` keeps the old auto-select
behavior. This is still a file diagnostic, not a DOS drive letter.

FAT12/16/32 geometry and the explicit read-only exFAT parser use the same
validated partition spans. EFI, hidden and unknown MBR types and GPT
non-Basic-Data types do not acquire a DOS data slot. Whole-transfer bounds
and a volume shorter than its enclosing partition are enforced before
sector translation. MBR extended/logical partitions and 4K sectors are
not in this candidate. Existing integrated FAT and exFAT write/redirector
entry points are unchanged.

Next: connect FAT slots to a separate read-only DOS block driver. For NTFS
and exFAT, reuse the existing FreeDOS redirector approach rather than
presenting their sectors to DOS as FAT media. Test that two letters expose
different contents in one boot, do not shadow existing letters, and refuse
writes, out-of-range reads, and stale media mappings. Keep firmware and
the working boot menu unchanged.

The provisional FAT unit map translates dense DOS unit indices into
validated sparse slots (for example, units 0 and 1 can be slots 1 and 4).
The entire scan must succeed before any unit can be published. The map
refuses more than four FAT volumes rather than silently hiding some and
is permanently retired on observed media change. It is not a DOS driver
on its own: the next patch will connect it to the DOS device header and
a bounded, read-only provider service.
