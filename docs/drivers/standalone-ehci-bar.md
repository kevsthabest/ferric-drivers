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
rules where their bounds apply. It takes exclusive FD0B PCI claims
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
synthetic address. Its claim callbacks model FD0B ordering, not a DOS
broker. The only configuration-data writes are the emulator's BAR0
assignment and rollback, and PCI COMMAND stays unchanged. A separately
reviewed read-only aperture proof, actual broker binding, and activation
integration would be needed before any live use on the NEC.


## Paired cold-start rehearsal

`rehearse_dynabook_pair` extends the single-device rehearsal above.
It requires primary OHCI bus mastering off, claims all three functions
and the primary and paired MMIO windows, then repeats the PCI census.
In the simulated backend it assigns .1 before .2 and restores .2 before
.1 with both decodes off. If the second write is ignored, the first
is restored. Unexpected identity, command or address readback retains
custody. Only the single-device transaction has a QEMU adapter.
The paired operation has no native backend and does not bridge the
decode-off state to the memory-enabled admission fixture.

The USB workflow builds the FD0B broker from 5cc9048e5c8e6ee5d3f90f8e0d260501608cf347.
The provider's FD07 lookup checks for a conflicting legacy broker.
