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
not DynaBook tools. This uses the existing FD0B broker and the same VDMAD
lock/unlock service as OHCI. It maps exactly one read-only, uncached EHCI
page through Jemm, then unmaps it before releasing broker custody. There is
no controller MMIO write, PCI data write, BIOS handoff, or activation entry.
An ambiguous release blocks another attempt and unloading; status 7 tells
the DOS client to retain its arena for the rest of the boot.

Build with `sh scripts/build-ehci-emulated-prepare.sh`. Run
`python3 scripts/test-ehci-emulated-prepare.py BASE.IMG IDLE-BIOS.BIN FRES.JLM`
with the pinned FreeDOS/Jemm floppy, the SeaBIOS USB-disabled fixture used
by the USBHOST tests, and the pinned FD0B broker. The test checks two
successful prepare/release cycles in one boot and unloading both modules,
plus refusal without EHCI or the broker. Pass `--integrated FERRIC.JLM`
to check the FD01 coexistence refusal. To exercise a page-free refusal
without running activation code, build with
`FERRIC_EHCI_TEST_RETENTION=1` and run the harness with `--retain`;
the alternate EHCHOLD fixture verifies that retry and unloading of both
the provider and broker are refused after the injected cleanup failure.

## Emulator-only 512-byte high-speed read

`FERRIC_EHCI_EMULATOR_READ=1 sh scripts/build-ehci-emulated-prepare.sh`
builds the separate `EHCSECT.JLM` and `EHCSECT.COM` artifacts. They
accept only the already-configured, idle QEMU EHCI controller with no
companions or legacy support. This fixture uses the same typed broker
claim and pinned arena, then reuses the integrated EHCI queue layout,
port reset, enumeration and read-only SCSI stack. It does not assign a
BAR, wake a controller, request BIOS handoff, or start a companion.
Mastering is enabled only after reset with a positively checked idle
controller and published queue readback. Before returning the sector,
the fixture verifies controller halt and clears PCI mastering. It
retains all published resources until guest power-off.

Run `python3 scripts/test-ehci-emulated-read.py BASE.IMG IDLE-BIOS.BIN FRES.JLM`
with the same disposable pinned fixture inputs. QEMU attaches one USB
storage device to EHCI with read-only backing. The seed case must compare
all 512 bytes of sector 7; blank data must fail byte verification and no
device must fail the operation. Each case refuses retry and provider/broker
unload after publication. This is not a mounted DOS drive, a shipping
EHCI driver, a drain measurement, or a physical hardware test.


## DynaBook NEC admission (offline)

The separate `ehci_nec` module targets 00:0C.0/.1 (1033:0035 rev 41)
and .2 (1033:00E0 rev 02). The [cold scan](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-hwscan.txt)
shows unassigned BARs on .1 and .2. This layout refuses before MMIO.
The [Stage H report](../hardware/dynabook-ss2000m-ehci.txt) supplies
the NEC 0.95 capability signature and assigned addresses. Its active
state also refuses. The intermediate idle fixture is synthetic.

Only a backend that holds exclusive group custody and independently
proves aperture safety and firmware handoff may submit a decoded,
non-mastering group. Require a halted EHCI, no active schedules,
interrupts or CONFIGFLAG, and the recorded capability signature.
Recheck all PCI functions and routing around the unpublished DMA pin.

HCSPARAMS 0x2395 has bit 7 set. Under the
[EHCI routing rules](https://www.intel.la/content/dam/www/public/us/en/documents/technical-specifications/ehci-specification-for-usb.pdf)
(2.2.3 and 2.2.5), read five low nibbles at BAR+0x0C. Never infer
physical routing from the QEMU fixture or the integrated log's owner
labels. The report lacks the raw map. Validate this interpretation
on the older NEC revision before enabling routing. Unit tests cover all
32 binary assignments, invalid destinations, capacity, and map drift.

The [native Jemm adapter](nec-ehci-jemm.md) now implements NecIo and
the FD0B group transaction for already decoded controllers. Cold BAR
provisioning, power transitions, DMA start and port ownership changes
remain outside this package. Before activation, prove platform aperture
reservation and verify each OHCI destination is operational with its
own pinned resources. Keep the
emulated ICH9 path isolated. No boot edits or physical writes.

The [SD capture](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-m7101-sd.txt)
also used 0xFE000000 in a separate run. Reject that occupied window.
The [alternate firmware layout](../hardware/BIOS-HARDWARE-REFERENCE.md)
has three bus-master-enabled functions and different BARs, so it must
also refuse before any assignment. Both cases have offline regressions.
