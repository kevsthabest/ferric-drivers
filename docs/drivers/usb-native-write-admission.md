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
