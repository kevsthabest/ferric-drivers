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

## FreeDOS/Jemm ownership rehearsal

The separate `EHCPREP.JLM` and `EHCPREP.COM` artifacts are an alternative
FD0C preview for disposable QEMU guests, not additions to regular USBHOST and
not DynaBook tools. This uses the existing FD07 broker and the same VDMAD
lock/unlock service as OHCI. It maps exactly one read-only, uncached EHCI
page through Jemm, then unmaps it before releasing broker custody. There is
no controller MMIO write, PCI data write, BIOS handoff, or activation entry.
An ambiguous release blocks another attempt and unloading; status 7 tells
the DOS client to retain its arena for the rest of the boot.

Build with `sh scripts/build-ehci-emulated-prepare.sh`. Run
`python3 scripts/test-ehci-emulated-prepare.py BASE.IMG IDLE-BIOS.BIN FRES.JLM`
with the pinned FreeDOS/Jemm floppy, the SeaBIOS USB-disabled fixture used
by the USBHOST tests, and the pinned FD07 broker. The test checks two
successful prepare/release cycles in one boot and unloading both modules,
plus refusal without EHCI or the broker. Pass `--integrated FERRIC.JLM`
to check the FD01 coexistence refusal. To exercise a page-free refusal
without running activation code, build with
`FERRIC_EHCI_TEST_RETENTION=1` and run the harness with `--retain`;
the alternate EHCHOLD fixture verifies that retry and unloading of both
the provider and broker are refused after the injected cleanup failure.
