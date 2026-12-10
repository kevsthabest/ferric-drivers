# Offline EHCI BAR0 assignment rehearsal

This adds a decode-off PCI BAR transaction in the USB host library, not a
native BAR writer or boot artifact. The DynaBook policy selects only the
NEC 1033:00E0 rev 02 at 00:0c.2, with the matching NEC 1033:0035 rev 41
siblings at 00:0c.0 and .1. Both the target and companion .1 must have
BAR0 zero and PCI I/O, memory decode and bus mastering off. Nothing
changes on .0 or .1 in this rehearsal.

The fixed pair 0xFE000000 and 0xFE001000 was observed in the
[Stage H capture](../hardware/dynabook-ss2000m-ehci.txt), not discovered to
be free today. The [hardware reference](../hardware/BIOS-HARDWARE-REFERENCE.md)
records a different firmware-configured BAR/command state, which this
rehearsal intentionally rejects. A platform backend must first prove the
whole 8 KiB is reserved for this exact pair, both BARs fit in 4 KiB each,
and the range is outside RAM, ROM and chipset decodes. A quiet PCI
census isn't enough, and no native backend is provided here.

The transaction checks the bus-0 BARs, ROMs and PCI/CardBus forwarding
windows without sizing writes; it uses the existing integrated collision
rules where their bounds apply. It takes exclusive FD07 PCI claims
(kind 1) for .2 and .1 and one kind-6 MMIO claim for the pair, then
rechecks both the aperture evidence and the census while those claims
are held. Only then may BAR0 of .2 be written. Its exact readback is
required, followed by restoration of 0 and a second exact readback
before releasing in reverse order. Unexpected readback or ambiguous
cleanup keeps custody; the caller may not retry or unload. This is not
an allocator and never leaves a successful assignment behind. It never
touches PCI COMMAND, maps MMIO, resets, wakes, enables DMA, or routes ports.

Run normal host tests with `sh scripts/run-host-tests.sh ehci_bar`.
`sh scripts/test-ehci-bar-qtest.sh` runs the same transaction on the
unassigned BAR of a disposable paused QEMU Intel EHCI device with a
synthetic address. Its claim callbacks model FD07 ordering, not a DOS
broker. The only configuration-data writes are the emulator's BAR0
assignment and rollback, and PCI COMMAND stays unchanged. A separately
reviewed read-only aperture proof, actual broker binding, and activation
integration would be needed before any live use on the NEC.
