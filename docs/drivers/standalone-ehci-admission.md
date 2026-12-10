# Standalone EHCI admission

This is the read-only admission step for a separate USB 2.0 controller owner.
It reuses the USB host broker/pin contracts, EHCI register definitions, and
capability decoder. It does not expose an EHCI load or start command in DOS.

An adapter must claim the exact bus-0 PCI function before reading its already
configured, uncached MMIO page. The admission accepts only a 32-bit memory BAR
with memory decoding on and bus mastering off. It checks that EHCI is halted,
both schedules and interrupts are disabled, port routing remains with the
companions, and the legacy capability does not advertise BIOS/OS ownership or
enabled SMI sources. The adapter pins a 16 KiB arena, chooses two aligned
contiguous pages for async queues and buffers, and rechecks the PCI and
controller state before returning the unpublished resources. Failure unwinds
only resources not published to hardware; an ambiguous rollback must retain
ownership in the adapter. A successful admission is not a DMA drain witness.

The integrated recon is intentionally not used here: it can assign a zero BAR,
wake a PCI device to D0, and enable PCI mastering before it has a pinned arena.
This standalone step instead refuses those cases. The integrated source
documents a zero BAR on the DynaBook's NEC EHCI controller, so the emulator
result does not imply that the current laptop setup is ready. Controller reset,
queue activation, and companion port handoff remain separate.

Run the host tests with `sh scripts/run-host-tests.sh ehci_admission`.
`python3 scripts/test-ehci-admission-qtest.py` samples a stopped, disposable
QEMU EHCI controller and runs the same Rust admission test against its real
register values. In that test only the harness assigns a synthetic BAR and
sets PCI memory decode; the guest CPU stays stopped and mastering is never
enabled. Broker/VDMAD callbacks in this test are fixtures, not DOS services.
