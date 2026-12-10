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

This proves shared root-port routing and the recipient's root-hub
control, not enumeration or HID/block transfers across the shared
link. The already-tested DOS disk/mouse integration still covers
independent controller buses. A shared-link DOS test would have to
start both OHCI controllers without pre-enumerating clients, then
enumerate the newly arrived devices after the handoff, binding each
to the correct standalone owner and keeping both ownership claims.
