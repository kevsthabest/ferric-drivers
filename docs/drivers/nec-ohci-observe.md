# Passive NEC OHCI observation (SS 2000M)

This review fixture is separate from the NECMIX mouse/FAT candidate. It does
not replace NECMIX or change Option 7. It has no USB start or storage verbs,
does not install INT 33h, writes no PCI configuration data or controller
registers, and allocates no DMA arena. It identifies the exact chipset /
primary OHCI function, checks the pinned aperture and sibling BARs, maps a
single uncached read-only page, takes two controller snapshots, rechecks PCI
state, and releases the mapping. An ambiguous release blocks unload and repeat.

Build with `FERRIC_USB_PREP=6 sh crates/ferric-usb-provider/build.sh`.
Use only a reviewed copy in an isolated diagnostic boot with no Ferric core,
USB residents, or competing operator. No new hardware run is authorized by
the build. Neither the JLM nor client belongs in the normal startup batch.

`NECOBS.COM` prints the observation status and PCI command, both hexadecimal:

- `0000`: both snapshots match the idle-looking controller shape. It does **not**
  prove exclusive ownership, completion of outstanding DMA, or permission to start.
- `0002` / `0003`: required PCI state or exact NEC topology not found.
- `0004` / `0005`: mapping failed or PCI state changed.
- `0007`: mapping release uncertain; stop without retry or force-unload.
- `0008` / `0009`: unrecognized DOS reply or missing observer.
- `0021`–`0028`: unreadable, wrong revision, firmware-owned, active,
  command pending, queue published, controller fault, or unstable, respectively.

`FFFF` means the PCI command value is unavailable. The archived `0006`
capture motivates the fixture but is not a claim of current controller state.
