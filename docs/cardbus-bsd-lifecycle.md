# CardBus lifecycle: BSD comparison

Scope: compare driver attach, interrupt routing and orderly teardown. No
change to Ferric's runtime, coordinator, boot profiles or DMA policy.

| Boundary | Upstream comparison | Ferric decision |
| --- | --- | --- |
| Attach | [OpenBSD](https://github.com/openbsd/src/blob/master/sys/dev/pci/pccbb.c#L653-L681) and [FreeBSD](https://github.com/freebsd/freebsd-src/blob/stable/13/sys/dev/pccbb/pccbb_pci.c#L549-L597) share the ToPIC97 setup path for ToPIC100. Their slot, PCI interrupt and low-voltage setup is useful comparison evidence, not a register recipe for every board. | Keep the pinned bridge/sibling snapshot and verified restore path. Claim every broker resource before PCI/socket access; do not transplant platform register values. |
| Interrupts | BSD sets PCI function routing; [OpenBSD's Atheros front end](https://github.com/openbsd/src/blob/master/sys/dev/cardbus/if_ath_cardbus.c#L189-L233) establishes the handler after function enable and unwinds enable if that fails. | Keep endpoint and bridge responsibilities separate. The probe-only path is not an operational interrupt bring-up; no interrupt route changed here. |
| Orderly detach | [OpenBSD Atheros detach](https://github.com/openbsd/src/blob/master/sys/dev/cardbus/if_ath_cardbus.c#L157-L187) checks the radio detach result before unhooking interrupts and unmapping. [FreeBSD's bridge detach](https://github.com/freebsd/freebsd-src/blob/stable/13/sys/dev/pccbb/pccbb.c#L261-L305) requires children to detach before turning off the socket; its [CardBus card removal helper](https://github.com/freebsd/freebsd-src/blob/stable/13/sys/dev/cardbus/cardbus.c#L236-L249) also returns on child errors, although some callers do not propagate that error. | [Ferric's session stop](../crates/ferric-cardbus/src/provider.rs) refuses while a consumer is attached. After detach, failed child-idle/release verification retains power, mappings and claims; it blocks both reattach and a new start. Keep that fail-closed behavior. |
| Write posting | [OpenBSD](https://github.com/openbsd/src/blob/master/sys/dev/pci/pccbb.c#L598-L603) and [FreeBSD](https://github.com/freebsd/freebsd-src/blob/stable/13/sys/dev/pccbb/pccbb_pci.c#L447-L452) enable posting at bridge init. [Ferric's Profile 8 evidence](https://github.com/kevsthabest/ferric-drivers/pull/19#issuecomment-7427611983) has that bit clear at preflight and during the diagnostic. | Do not copy the BSD setting. The [CardBus spec's bit-10 description](https://0x04.net/~mwk/doc/pcmcia/volumes/11-ho-70.pdf#page=90) discusses acceptance by the target, not CPU visibility beyond the M1644. Neither reviewed BSD detach path supplies that missing witness. |

Host regressions check consumer refusal with zero additional hardware calls,
child-idle refusal without invoking release, and child-release refusal without
power-down, unmap, configuration restoration, or claim release. Explicit mock
recovery is tested only after the refusal is cleared; it is not permission to
retry a formal hardware run. [Standalone DMA shutdown](cardbus-dma-shutdown.md)
keeps isolation and host-visible drain separate; no DMA enablement here.
