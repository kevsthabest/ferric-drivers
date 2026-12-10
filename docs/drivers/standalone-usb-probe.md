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
