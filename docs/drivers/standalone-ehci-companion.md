# Shared EHCI/OHCI root-port proof in QEMU

Run `sh scripts/test-ehci-companion-qtest.sh`. This is an active
route-only test of shared root ports, separate from the independent-bus
MIXFAT/INT 33h FreeDOS test. It creates a blank read-only synthetic disk
and a disposable CPU-paused Q35 guest. The QTest port and PCI writes are
confined to that guest; no DOS or physical adapter is provided.

The topological fixture is explicit: ICH9 EHCI at 00:05.7, OHCI at
00:05.0 registered with its master bus and first port 0, and OHCI at
00:05.1 registered with the same master bus and first port 3. Six ports
split 3+3. USB 2.0 storage occupies EHCI connector 1 and a USB 1.x mouse
uses connectors 2 and 5. The exact config-space identities and HCSPARAMS
are checked. The QEMU port-route array is not used to discover topology;
the test knows the layout it installed. That is not the way to discover
the wiring of a real controller.

The fixture uses the existing `configflag_safe` and `decide_owner`
policy with two separately observed OHCI ready states. An OHCI witness
requires its own PCI function and BAR, memory decode and mastering,
operational root-hub state, reserved synthetic HCCA address, and no
interrupt enables. Its DMA schedule lists stay disabled. The test
demonstrates CONFIGFLAG stays clear if neither or only one companion
is ready. With both ready, it claims the ports and performs the same
bounded split as the integrated driver: only the high-speed device
enables on EHCI reset. Both full-speed devices are handed off. The test
requires their EHCI connect bits to disappear, their exact matching OHCI
root ports to report connection, and reset on each destination root
hub to enable that port. Storage remains enabled on EHCI. EHCI bus
mastering stays off and no EHCI queue memory is published.

A second boot suspends OHCI .1 after CONFIGFLAG becomes active. The
per-port handoff must see fresh readiness, refuse that OWNER write and
leave the port connected but unserved, not route to the wrong OHCI.
Power-off of the disposable VM is the test's teardown; it does not
claim a global CONFIGFLAG rollback or a safe native unload protocol.

This first test proves shared root-port routing and the recipient's
root-hub control, not enumeration or HID/block transfers. The separate
FreeDOS fixture below adds that traffic proof.

## Shared-link FreeDOS traffic

The separate mode-4 fixture extends this exact shared controller
topology into FreeDOS. It starts from the already decoded PCI BARs
that the USB-idle SeaBIOS assigned. It does not assign or size BARs,
do SMM handoff, change power policy or load Ferric.JLM. The runner
starts fixed QEMU device identities; it does not infer physical
companion topology from PCI adjacency.

It claims all three PCI functions through one real FD07 broker and
pins three disjoint arena spans through Jemm/VDMAD before controller
startup. Both OHCI companions become operational with interrupts and
endpoint schedules disabled. Each handoff independently rechecks the
two readiness witnesses. After verifying the destination root-port
connections, the fixture enumerates the mouse on the primary OHCI
only, arms its existing polling queue, and serves high-speed storage
on EHCI through the original read-only FAT block frontend. The
second companion's keyboard is routed but not enumerated or exposed
to DOS. This experimental fixture assumes no hotplug and retains all
claimed resources to emulator power-off.

Build with `FERRIC_EHCI_EMULATOR_READ=4 sh scripts/build-ehci-emulated-prepare.sh`.
Run `python3 scripts/test-ehci-emulated-fat.py BASE.img IDLE-BIOS.bin FRES.JLM --shared-companions`.
It positively verifies two file reads from C: around a QMP-injected
DOS INT 33h mouse test and a DOS write-protected response. SHRM33
installs a limited mouse TSR only if the vector is unowned (or a
stub IRET) and the shared provider reports its mounted mouse ready.
The test exercises signed relative movement, clamped position,
read-and-clear, and a button release without spurious motion. A
separate control installs a sentinel INT 33h owner first; SHRM33
must refuse it and the sentinel still answers while the FAT drive
remains usable. Without the second OHCI function the start refuses
before claiming anything and both JLMs unload.

SHRMSE remains available as a lower-level peek at the routed mouse
report. SHRM33 is a small, polled DOS fixture: no cursor painting,
event callbacks, native hotplug or general mouse-driver replacement.
These are emulator-only proofs, not a DynaBook boot image or claim
about native USB readiness.
