# Standalone USB inventory preview

USBHOST.JLM (FD0C) and USBINFO.COM are a separate, inventory-only
FreeDOS/Jemm preview. They find OHCI and EHCI functions on primary PCI
bus 0 without the integrated FERRIC.JLM. This is not yet a USB driver:
it does not map controller registers, activate hardware, install hooks,
allocate or release DMA, enumerate endpoints, or mount drives.

Use the pinned build container: `sh crates/ferric-usb-provider/build.sh`.
This does not replace the integrated binary or any installed profile.
In a disposable QEMU FreeDOS boot run JLOAD USBHOST.JLM, then USBINFO.
With an integrated resident already present, attach refuses. If the
integrated core is loaded after this inventory-only module, the inventory
verb refuses before it scans PCI. The PCI selector is saved and restored
around every read; no write to PCI configuration data occurs.

USBINFO status 0 reports four-digit hexadecimal counts for OHCI and EHCI.
Status 9 means no FD0C resident, 5 means the reply was refused or invalid.
A 0 count is not an error, and says nothing about controllers behind PCI
bridges. Future real device support requires the separate resident to own
controller, DMA and interrupt lifetime. No physical run is requested.

FD0C is provisional for this preview. FD0B is left available for the
resource-broker ID proposed by ferric-drivers PR #87.

## Opt-in prepare/release diagnostic

Build separately with FERRIC_USB_PREP=1. USBPREP embeds its own unpublished
16 KiB conventional-memory arena. It requires the reviewed FD07 FRES
broker (DDB name and service ABI checked; a second FRES at FD0B is refused), chooses a single OHCI function
on bus 0, borrows the broker claim and VDMAD pin, checks geometry and PCI
state, then returns both resources. Ambiguous cleanup keeps the DOS arena
resident and blocks module unload. No controller image, MMIO mapping,
bus-master enable, or hardware stop is attempted.

Status 0 is only a clean prepare/release. Status 1 means rejected
memory geometry; 2 means controller state unready or changed; 3 means
no unique OHCI function; 4 means broker/claim/pin refused; 5 means an
incompatible or integrated resident; 7 means retained. The default
inventory build stays byte-identical and has no prepare verb.

### Emulated ownership check

The USB CI prepares and releases twice in the same disposable FreeDOS/Jemm
session with the pinned FD07 broker, then unloads both modules. For this case
only, a pinned SeaBIOS build assigns PCI BARs as usual but skips USB bring-up,
so the emulated OHCI starts with bus mastering off without any guest tool
changing the PCI command register. The stock-firmware inventory and refusal
cases still run independently. This verifies the real broker/VDMAD acquisition
and release path. It does not activate OHCI, exercise USB transfers, establish
DMA drain, or qualify a physical controller.

The OHCI host library shares port power/reset and root/external hub discovery
behind one internal routine. The integrated regression boot checks that
the unchanged USBPROBE client still finds the hub and both HID devices on
their expected downstream ports. That check exercises the existing
FERRIC.JLM entry, not standalone activation or delivery to DOS mouse apps.

### Disposable-QEMU enumeration fixture

Build mode `FERRIC_USB_PREP=2` creates separate **USBEMU.JLM / USBRUN.COM**
for QEMU only, with the pinned idle BIOS above. The two normal USBHOST
builds have no start verb. The fixture checks QEMU fw_cfg and its OHCI
PCI identity, then uses the same exclusive broker claim, checked BAR
and locked conventional-memory arena as USBPREP. Only after reset and
descriptor readback does it enable bus mastering and use the shared
enumerator. At the end it verifies controller stop and bus mastering off.
It keeps the arena and broker claim resident until guest power-off even
when stop succeeds; the stop result is not a DMA drain witness.

The DOS result reports a descriptor/device count and discovery class
bits (1 mouse, 2 keyboard, 4 mass storage, 8 gamepad). These are not
installed DOS services: no INT 33h, disk mount, or read/write services
are provided. QEMU CI checks the hub and three devices, an empty bus,
and refusal without the broker. Do not stage this fixture on the laptop.

`USBREAD.COM` is a second emulator-only client. It issues a read-only
bulk transfer for one fixed 512-byte sector using the detected mass-storage
device, then verifies every returned byte after the controller has stopped.
CI exercises both the expected sector and a blank disk that must fail byte
verification. This is a real storage transfer, not a DOS drive-letter mount.

The disposable DOS drive mount uses the separate `USBRO.SYS` (load in
CONFIG.SYS) and `USBFAT.COM` (run after FRES and USBEMU are loaded).
Unlike the enumeration and one-sector checks, this boot keeps the OHCI
controller running and the arena pinned so DOS can issue repeated reads.
The frontend refuses DOS writes and the provider exports only the
BPB, read-sector and media-check operations, using the existing driver
code with no FERRIC.JLM resident. The QEMU test lists and reads a file
through C: on a read-only FAT12 image. This fixture does not support
hotplug, writes, unload, or physical hardware.

### Standalone EHCI DOS volume (QEMU only)

Run `FERRIC_EHCI_EMULATOR_READ=2 sh scripts/build-ehci-emulated-prepare.sh`
to build EHCFAT.JLM, EHCFAT.COM and the unchanged USBRO.SYS DOS block
frontend. Load USBRO.SYS in CONFIG.SYS, then load FRES.JLM and EHCFAT.JLM
before running EHCFAT.COM. The fixed fixture accepts only an already
configured, idle QEMU EHCI controller and a FAT12/FAT16 volume established
by the integrated read-only storage stack. It uses the same typed FD07
claim, uncached register mapping and pinned VDMAD arena as EHCSECT.
It never assigns a PCI BAR, sets up a companion or performs firmware
handoff. This is a disposable emulator boot, not a real-device procedure.

Unlike EHCSECT, EHCFAT leaves a successful session running and makes
only BPB, read-sector and media-check available to the existing DOS
frontend. The frontend rejects DOS writes. An unsuccessful mount never
publishes the DOS volume; after hardware may have seen a queue, custody
is retained until power-off even if the controller can be stopped. Both
a second mount and unload of either provider or broker are refused.
No hotplug, write capability, FAT32 DOS mount or physical controller is
qualified here.

`python3 scripts/test-ehci-emulated-fat.py BASE.img IDLE-BIOS.bin FRES.JLM`
boots the fixture on an isolated emulated controller, lists C: and reads
a known file twice from a read-only FAT12 disk, with an absolute DOS write
forced to return its write-protected error between the reads. It also runs blank and
absent-device controls and checks that retained ownership cannot be released.

For the mixed-controller QEMU test only, build with
`FERRIC_EHCI_EMULATOR_READ=3` instead. This produces MIXFAT.JLM/COM
and USBMIX.SYS, using a provisional FD0E device and FD07 owner. This
keeps the OHCI mouse module on FD0C, and does not take FD0D from audio.
USBMIX.SYS differs from USBRO.SYS only in the fixture ID it queries.
Regular one-controller artifacts keep their previous IDs.

Pass `--ohci-mouse-dir <directory>` to the same FAT test, pointing to the
verified OHCI mouse fixture's USBEMU.JLM, USBM33.COM and M33TEST.COM
from PR #108 (4b047f29a9923f2aac3b7cdf72fb92b110ccc708).
Each disposable boot checks two file reads around a real USB mouse motion
and button report via DOS INT 33h, write protection, and retained
ownership of both drivers. The two runs reverse the controller startup
order. The mouse and disk are on independent QEMU OHCI and EHCI devices;
this is not a proof of routing or companion-controller ownership on a
shared chipset, nor a hardware test.
