# USB and mouse extraction order

1. Move controller-independent descriptors and boot-mouse report parsing
   into ferric-usb-core without changing behavior. The integrated OHCI
   path uses that same code during the transition. Extract USB mass storage
   command encoding, sector validation, and media classification into
   the same helper crate; this shares protocol code, not hardware I/O.
2. Separate the Jemm platform layer from the controller. OHCI/EHCI now
   call the existing MMIO map, PIT wait, and DMA-region primitives through
   the platform layer, with no Rust dependency on the legacy CardBus
   implementation. The next runtime cut is moving USB controller ownership
   behind a separate resident service; preserve PCI and interrupt order.
   Keep the OHCI companion available to EHCI; require explicit transfer
   of port ownership and a clean, fail-closed shutdown. Enumerate
   keyboard, mouse, hub and storage in emulation before changing a boot.
3. Preserve the existing block-service ABI (geometry, read/write, flush
   and media change) behind the USB provider. Let the DOS block device and
   EXFAT/NTFS clients choose a single compatible owner. Validate attach,
   read/write, flush, eject and media changes before retiring FD01 fallback.
4. Move the resident INT 33h service separately. Preserve both PS/2 and
   USB input, wheel and buttons, and real-mode plus DPMI callbacks. Keep
   the legacy owner exclusive until the new frontend has parity.

## Standalone status

The default inventory and opt-in prepare/release modules don't activate
a controller. The separate disposable FreeDOS fixtures do: the OHCI
fixture reads FAT12 and copies a FAT16 file to the boot floppy; the EHCI
fixture reads FAT12 at high speed. Independent buses work in either load
order. On the shared emulator topology, the same DOS session reads the
EHCI drive and uses an OHCI mouse through a limited real-mode INT 33h
service. These are read-only drives, not replacements for the integrated
write/eject/media-change service or the full mouse implementation.

See the [USB inventory and OHCI fixtures](standalone-usb-probe.md) and
[shared EHCI/OHCI cases](standalone-ehci-companion.md) for exact build
modes and test commands. The NEC start build is source-review only;
don't reuse the emulator binaries on a physical controller. Its admission
requires already-decoded PCI resources and refuses an unexpected live
state. Archived BAR values do not authorize programming an address.

Keep the working integrated driver and boot profile in place until the
standalone native path is reviewed and verified. The practical checks
for a new standalone profile are a read from a disposable USB drive and
mouse movement and click through a DOS application in the same boot.
Drive writes, hotplug/eject and mouse callbacks are separate capabilities,
not inferred from those checks.

## Teardown prerequisite for the new resident

The existing EHCI shutdown loop waits for HCHalted, but on timeout it
still returns ports to the OHCI companions and clears its DMA pointers.
Do not reuse that timeout fall-through as a standalone unload contract.
The new service must distinguish not running, confirmed halt, and
timeout/uncertain state. On uncertainty it retains the controller and
DMA resources, does not report a safe handoff, and forbids unload.
OHCI also needs its own stop evidence; its legacy fixed wait is not a
portable completion witness. This change does not modify either legacy
shutdown path.

The portable EHCI halt helper now returns positive evidence only after
HCHalted is set and both schedules are off. It does not release DMA,
unhook interrupts or transfer ports, and is not a memory-drain proof.
The next standalone JLM must own that decision and retain resources on
any error. Existing FERRIC.JLM still uses its legacy teardown.

The OHCI helper checks that software reset completed, the controller is
suspended, and its lists are disabled. It rejects firmware ownership,
pending reset, controller faults and unavailable registers. The legacy
shutdown still does not use it. A standalone owner must also establish
client quiescence and preserve resources on any unconfirmed result.

## Controller library

The original OHCI/EHCI runtimes and FAT helpers now live in
ferric-usb-host. FERRIC.JLM provides a link-time adapter for PCI and port
access, Jemm mapping/locking, delays, and the existing INT 33h state.
The old DOS verbs and block-service table still dispatch to the same
implementations. This is a source/library boundary: a standalone JLM
needs its own adapter, install gate, and exclusive ownership lifecycle.
The two old controllers must never coexist with new owners on the same
hardware. Keep the integrated profile as the fallback.

## Standalone OHCI admission

The legacy initializer sets PCI bus mastering before mapping the controller
and before validating its transfer-memory lock. The standalone path must
not call it as-is. Its admission helper claims the bus-0 function first,
checks OHCI identity and a valid memory BAR with mastering off, pins a
checked 16 KiB conventional arena, and then rechecks PCI state. It never
starts bus mastering or publishes a pointer. Only unpublished resources
can be returned through this helper. The next runtime change must use
that prepared result, and keep the lease if activation or stop is
uncertain. This does not change the legacy initializer.
