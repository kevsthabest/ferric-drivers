# DynaBook candidate: standalone USB write admission

This is a build/review contract, not a dispatch order. Do not change Option 1
or 7, stage packages on the target, or attach or write physical media as part
of this review. The production read-only modules and integrated exFAT path
stay independent of the write-test candidate.

| Format | Existing evidence | Needed in the DynaBook candidate |
|---|---|---|
| FAT12/16/32 | Ordinary DOS create and persistent readback on emulated MBR/GPT | A separate opt-in native provider and compatible DOS block driver; reject out-of-partition/multi-sector requests before any partial write, distinguish successful cache flush from a transport acknowledgement |
| exFAT | File creation and DOS close errors verified on emulated MBR/GPT | A separate opt-in native provider with selected-volume and media-generation pins; scoped writable redirector, fully checked dirty/data/metadata/cache sequence |
| NTFS | Existing standalone read-only native path; read-only drive letter in emulation | Keep the three-entry read-only transport contract and deny all mutation requests in the combined boot |

The release candidate should boot with writes disabled if no reviewed spare
media order is present. The order specifies the controller and boot profile,
USB device identity, whole-device capacity and sector size, matching disk and
partition identity evidence, exact writable slots and ranges, filesystem and
volume identity, and native artifact pins. Never use a USB name or drive
letter for device identity. Require a matching in-session generation on every
operation. A medium change, ambiguous flush, ownership loss, or uncertain
write retires the writer for the boot. Never turn a failed claim into a
fallback write through a different provider. Do not offer writes to NTFS,
4K logical sectors, extended/logical MBR partitions or unsupported volumes.

The existing read-only mixed-mount package is useful as a separate
candidate; test writer binaries are not part of it. A true native write
candidate still needs its native driver binding and packaging reviewed.
Later testing requires Kevin's separate spare USB device. Start with
hash-pinned disposable contents, copy in DOS, power-cycle, verify file
contents on a read-only second boot, and compare every sector outside the
selected writable ranges. Do not format or use the known Ventoy stick.

## Verified read-only candidate

[Artifact 16466179635 from source run 48671535871](https://github.com/kevsthabest/ferric-drivers/actions/runs/48671535871/artifacts/16466179635),
source PR #137 head `0ba68832f6b9253a428fa861314577334ddb0eb5`.
ZIP SHA-256 `e94c8e4422412d92e3084a00e5caae9a3d026a0ea11372cf2e02b1a713bacc0a`.
All nine `USBMOUNT.SHA` pins and the exact ZIP inventory were verified.
Separate QEMU evidence logs demonstrate the three read-only drive letters
and the FAT and exFAT writer experiments; the ZIP contains **no writer**.
This is a candidate for bench review, not a live hardware result or
permission to stage the files.

## First native FAT profile candidate (unbound)

Build mode 16 emits distinct `NECFWR.JLM`, `NECFWR.COM`, `NECWRT.SYS`,
and `USBRWMNT.COM` files. It reuses the native NEC controller checks and
the existing FreeDOS request geometry, not the emulator's PCI admission.
The default artifact embeds a disabled pin and cannot report the DOS
write capability. The write driver refuses installation in that build.
The original read-only mode and redirector binaries are not replaced.

A future reviewed spare-media build needs a 1,048-byte `FATPIN01` record:
eight literal ASCII magic bytes, one 1-based physical slot byte, three
zero bytes, three little-endian u32 values (whole disk sectors,
partition first LBA, partition size), then the complete 512-byte LBA 0
and complete 512-byte selected volume boot sector from read-only
inventory. Build mode 16 checks the separately supplied SHA-256 before
embedding that record. The native runtime additionally validates the
complete partition table, exact selected geometry, both sector pins and
the same live media generation. The pin binds one FAT partition only;
other volumes may be read, but their writes and explicit flushes are
refused. Device serial/identity should also be verified by the later
operator/coordinator independently of the sector pins: a clone of the
spare disk would reproduce those bytes.

The admitted map cannot be rebound. Loss of the medium, failed sector
write, or failed cache synchronization retires writing for that boot;
there is no automatic retry or fallback. A valid DOS sector batch can
still have persisted a prefix after a transport error, so this is
not journaling. Do not treat write completion as verification after a
reboot. This draft is not a spare-media order, not an exFAT native write
candidate, and has not been run on hardware.

## Combined offline candidate

Mode 17 builds the distinct native `NECXWR.JLM`/loader with
`NECWRT.SYS`, `USBXWMNT.COM`, and companion `EXFATNX.JLM` (use
`EXNWRDIR.COM`) and `NTFSNX.JLM` (use `NXREDIR.COM`). The scoped
exFAT commit is available only to the exact new provider identity;
NTFS imports only existing read services and cannot write. The stable
three-entry read-only stack remains separate. When the optional FAT
pin is absent, the writer SYS refuses; the normal read-only FAT
driver remains a separate choice.

The exFAT record has the identical layout as the FAT record, with
eight literal bytes `EXFPIN01`; its SHA-256 is supplied separately.
Standalone exFAT admits exactly one clean, single-FAT, 512-byte-sector
volume per build, with its exact slot/range and disk/volume boot
sectors pinned, both boot regions independently verified at commit,
and a stable in-session generation. One new nonempty root 8.3
file at a time, up to 16 KiB; duplicate, overwrite, rename and delete
are not supported. Only a successful final close with checked cache
barriers counts. An uncertain write or cache result retires both
writers for that boot.

Mode 18 is the QEMU-only build of the same scoped writer paths with
synthetic media pins. It uses QEMU's separately checked controller
startup; there is no physical validation of the native path here.
CI reviews mode 17 with both pins absent and uploads only that
default-disabled package, plus mode-18 logs. Real spare-media
enabling, boot menu updates, and testing are all deferred.

### Post-review safeguards

The scoped provider no longer treats a rejected cache synchronization as a
durable write. A failed sector read requests sense immediately and retires
the transport generation even if sense is unavailable. Scoped read paths
also check live readiness; cross-writer retirement prevents the other
filesystem from continuing after uncertain I/O. Older, non-scoped USB
builds retain their existing flush compatibility behavior.

The unbound native review package is copied to a separate directory
before emulator builds. Its allowlisted files include the broker and
build provenance. Member hashes are checked again after emulator tests.

The combined candidate also uses the revised polled mouse handler: reset
disables the old callback before consuming queued reports; repeated show
does not accumulate a positive cursor count; and a callback can show or
hide immediately without recursively polling USB. Keep the first physical
mouse check read-only and isolated: EDIT cursor restoration and short
Transport Tycoon Deluxe clicks are still hardware test items.
