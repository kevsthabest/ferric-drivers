# Standalone NEC USB read-only NTFS candidate

The mode-10 NECBLK build is a separate review candidate, not a replacement
for the staged NECNEW/FAT boot. It keeps the same isolated SS 2000M NEC
ownership transfer, idle and PCI readback gates and permanent resource
retention. No installed boot profile or hardware dispatch is implied.

The DOS client activates mouse plus raw USB block reads before any filesystem
module binds. FAT detection does not gate this candidate: the medium must
enumerate, report an exact 512-byte logical-sector capacity through READ
CAPACITY(10), and the mouse must be present and arm successfully. This
candidate does not support hotplug, alternate controllers, arbitrary
sector sizes, multi-disk, or writes. Its storage/mouse refusal details are
hexadecimal:

- 34: no mass-storage interface enumerated
- 35: no supported exact storage capacity / readiness
- 36: no mouse interface enumerated
- 37: mouse periodic queue could not be armed

NECBLK (FD0C) offers exactly three trusted Jemm ring-0 block calls:
version, device info, and sector read. No DOS raw-sector dispatch or block
write/flush services are exposed by this mode. NTFSUSB.JLM binds the three
calls only after the exact provider identity and service table are verified;
it does not need Ferric.JLM, NTFS.JLM, FSLOAD, or USBDRV.SYS. NTFSCHK.COM
displays the byte length and CRC32 of the requested existing file with no
DOS create/write/eject calls. NTFSUSB is an alternate build of the existing
FD03 filesystem module, not a second owner to load alongside NTFS.JLM.

For a reviewed, isolated proof, use a known file on the stick and compare
the displayed size and CRC32; test mouse motion/buttons in the same boot.
Do not load older NEC tools, another mouse driver, Ferric.JLM, or another
USB owner alongside NECBLK. Prepare media before boot; do not force-unload
the driver after activation. Power-off is the exit from a retained boot.

The mode-11 USBBLK is the disposable QEMU build, not a DynaBook payload.
Its Apple OHCI rehearsal uses 512-byte-sector MBR and GPT NTFS fixture
disks, checks the same file on either side of a mouse gesture, refuses
a missing file and provider unload, and checks image bytes are unchanged.
Native mode 10 independently exercises absence, old client/provider, and
wrong hardware refusals in QEMU. Neither is positive DynaBook evidence.

This file-read test does not install a DOS drive letter. See the [partition and filesystem roadmap](usb-partition-support.md) for other combinations.
