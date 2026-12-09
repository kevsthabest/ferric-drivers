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
