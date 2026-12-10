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

The QEMU-only `USBMSE.COM` fixture reuses the integrated OHCI boot-mouse
periodic queue and poll loop. The harness routes a relative movement and
left-button event specifically to the QEMU HID mouse through the monitor
pipe. The DOS client must receive the exact signed motion and button from
the decoded USB report; an idle boot must time out without inventing a
report. This exercises USB mouse data, but installs no DOS INT 33h or
PS/2 hook.

The separate `USBM33.COM` emulator fixture exposes basic real-mode
INT 33h detection/reset, status/position, coordinate setting/ranges and
read-and-clear mickeys. The caller
`M33TEST.COM` uses only the standard mouse interrupt: QEMU verifies
signed movement, position, the held button and that a second motion
read returns zero. Another boot installs an existing INT 33h owner
and verifies that this fixture refuses without displacing it. This is
not a full mouse driver: no cursor drawing, callbacks,
protected-mode support, PS/2 integration, or physical hardware testing.

The combined disposable-QEMU `USBMIX.COM` boot uses the same DOS mouse
subset and read-only FAT drive together. The regression reads the same
file through C: before and after a verified INT 33h button/motion sample,
and neither driver needs FERRIC.JLM.

Build mode `FERRIC_USB_PREP=3` selects the documented SS 2000M primary
NEC OHCI function (`00:0c.0`) instead of requiring exactly one OHCI on
bus 0. It checks the companion functions and platform PCI identities
before passing the exact slot to the unchanged prepare-only contract.
It never uses historical BAR or command values. Older and later hardware
captures differ, and the later snapshot has mastering enabled; this is
not proof of fresh-boot state. An active primary still refuses admission.
The separate `USBNEC.JLM` build cannot activate the controller, does not
configure the companion/EHCI functions, and isn't a hardware test request.

Build mode `FERRIC_USB_PREP=4` is a source-review-only NEC enumeration
candidate, separate from both USBNEC.JLM and USBEMU.JLM. Its adapter
refuses any client mode except one-shot descriptor enumeration. It
requires the observed primary aperture to be re-read and exact, neither
sibling to alias it, memory decoding on, and bus mastering off. It
starts from the typed prepare token used by the emulator. Before its
first controller write, the same register check requires idle Reset
or Suspend with no firmware/legacy emulation owner, pending command,
fault, list enable, or published pointer. PCI identity, BAR and command
are checked on both sides of the read-only gate and again before master
enable. After publication, neither a clean controller stop nor a refusal
releases the claim or arena; only power-off ends the candidate session.

CI proves this binary refuses generic QEMU USB hardware without
activation, and exercises the common start path under the separate QEMU
adapter. It does not claim the actual NEC will admit, that its hardware
ports work, or that DOS HID/disk services are ready on the laptop.
No hardware run is requested and CI does not distribute this binary.

For this NEC candidate, a refusal includes a hexadecimal `reason=` on
the same line. It never changes whether the resources stay pinned.
`03` means the documented USB/platform topology was not observed;
`09` the primary aperture or sibling aliases refused; `0B` memory
decoding/mastering was not in the expected state; `0A` failed mapping.
`11` means PCI state drifted before a start step; `12` reset did not
complete; `13` descriptor or interrupt mask readback disagreed; `14`
master enable was refused or not confirmed; `15` schedule readback
disagreed; `16` the requested class operation could not start; `17`
identity/state was no longer reliable after the attempted start; `18`
stop could not be verified; `19` PCI command restore could not be verified.
Read-only idle refusals use `21` unavailable registers, `22` revision,
`23` firmware or legacy emulation owner, `24` controller/list still
active, `25` command pending, `26` stale descriptor pointers, `27`
controller fault, or `28` state changed between reads. The DOS exit
status and retention rules are unchanged; reason codes never authorize
retry, forced unload or a physical test.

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

A separate OHCI regression uses a read-only FAT16 image. FreeDOS copies
a 16,387-byte file across many sectors and clusters from C: to its
disposable A: boot floppy. The host verifies every copied byte and that
the USB disk image did not change. This exercises a normal DOS file
operation, not just one sector or a short TYPE of a directory file.

The DOS mouse test separately injects a button release after the verified
press and movement. It requires the release to clear the held state,
leave the position unchanged, and add no spurious mickeys. That case
also runs with the disposable read-only DOS drive mounted.


For source review, the consolidated USB workflow exercises both the
historical pinned OHCI mouse fixture and a fresh mouse build from the
same checkout as EHCI, separately from the stock inventory and NEC
refusal cases. The fresh mixed fixture covers DOS reads and both edges
of the USB mouse click. The separate companion/BAR QTests are named in
their documents. None of these tests changes a real boot profile.

### DynaBook primary OHCI: read-only disk and mouse review candidate

Build mode `FERRIC_USB_PREP=5` produces the separate NECMIX.JLM,
NECMIX.COM and NECRO.SYS source-review build. It does not change
the inventory, prepare-only, enumeration-only or emulator build.
The client checks the candidate's admission marker before requesting
startup and refuses if a real-mode INT 33h owner is already installed.

This path uses the mode-4 DynaBook identity, live primary aperture,
exclusive claim, arena pin and controller-idle checks. It does not
assign PCI apertures or configure the EHCI or secondary OHCI. It
publishes the limited real-mode mouse hook and read-only DOS block
service only if both devices are usable on the primary OHCI bus.
It checks PCI identity, command and sibling BAR aliasing before
publishing those services and on each subsequent poll or block call.
A mismatch stops new operations; it does not prove a hardware stop
or permit releasing a pinned arena. The DOS block frontend refuses
writes. No hotplug, eject, mouse callbacks, or unload after activation.

CI runs the positive mixed session against the existing emulator-only
provider, then checks that the native candidate refuses an absent
broker, generic QEMU controllers, and an already-owned mouse vector.
Neither path proves DynaBook port routing. Native output is not
uploaded by CI or meant to be installed in the working profile.
