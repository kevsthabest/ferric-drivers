# NECEHCI — standalone NEC EHCI admission review

Offline review package only. No staging, boot edits, physical execution
or storage writes are authorized. Preserve both profiles, the default
and installed packages. This is an alternative FD0C provider. It cannot
be loaded over the existing USB provider, FERRIC or the FD0E fixture.

The dedicated feature ss2000m-ehci builds NECEHCI.JLM and NECEHCI.COM.
The DOS client checks the provider marker before calling verb 0030h.
Use only the matching FD0B broker from this package in an isolated
review environment. Require an independent platform review of the
fixed 4 KiB register pages, RAM/ROM and chipset reservations and
firmware handoff before any physical use. PCI enumeration alone cannot
establish those facts. There is no cold-start allocator in this build.

The backend checks the broker ABI and identity, registers FD0C, claims
00:0c.0/.1/.2 and both MMIO ranges (F7EBF000+1000 and FE000000+2000).
Only an already decoded memory-only group with the expected BARs,
PCI D0 evidence and no conflicting PCI windows proceeds. The two OHCI
controllers must be idle, interrupt-disabled and clear of firmware
emulation. Read-only Jemm mappings use uncached pages. The NEC 0.95
signature, explicit five-port routing table and halted state are checked
around a VDMAD pin of the client's 16 KiB arena. No descriptor address
is published. Unpin, unmap in reverse, release claims and unregister.
Any uncertain cleanup retains custody and blocks unload.

## Status

- 0 — preparation and cleanup succeeded. No USB device was started.
- 1 — invalid arena or DMA geometry.
- 2 — wrong device, platform, power, firmware, mapping or idle evidence.
- 3 — cold layout. Disabled functions require separate provisioning.
- 4 — broker, resource or pin unavailable.
- 5 — provider mismatch or incompatible resident.
- 7 — uncertain state. Keep the resident and arena. No retry or forced unload.
- 9 — provider absent.

## Offline reproduction

In the repository build container, run
`FERRIC_NEC_EHCI=native sh scripts/build-ehci-emulated-prepare.sh`.
The independent fixture build uses FERRIC_NEC_EHCI=fixture, a distinct
marker and the QEMU signature. It replaces PCI and register samples only.
The Jemm dispatch, FD0B overlap rejection and prefix rollback, VDMAD
pin/release and unload checks are real. NECETST is excluded from this ZIP.
The native image must refuse QEMU's non-NEC hardware. No hardware pass
or physical bus-master activation is implied.
