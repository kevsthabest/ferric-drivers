# USB and mouse extraction order

1. Move controller-independent descriptors and boot-mouse report parsing
   into ferric-usb-core without changing behavior. The integrated OHCI
   path uses that same code during the transition. Extract USB mass storage
   command encoding, sector validation, and media classification into
   the same helper crate; this shares protocol code, not hardware I/O.
2. Move PCI/MMIO, DMA and interrupt ownership behind the standalone USB
   service. Keep the OHCI companion available to EHCI; require explicit
   transfer of port ownership and a clean, fail-closed shutdown. Enumerate
   keyboard, mouse, hub and storage in emulation before changing a boot.
3. Preserve the existing block-service ABI (geometry, read/write, flush
   and media change) behind the USB provider. Let the DOS block device and
   EXFAT/NTFS clients choose a single compatible owner. Validate attach,
   read/write, flush, eject and media changes before retiring FD01 fallback.
4. Move the resident INT 33h service separately. Preserve both PS/2 and
   USB input, wheel and buttons, and real-mode plus DPMI callbacks. Keep
   the legacy owner exclusive until the new frontend has parity.

The current slices only perform step 1. No USB driver is newly loadable, no
registers or interrupt vectors change, no installed profile changes.
Keep the integrated drivers until their replacements have evidence.
