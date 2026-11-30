# C4.11 CardBus contrast and gate

Date: 2026-11-29 (America/Halifax); follow-up review 2026-11-30.

## Latest physical evidence

- AgentD controller/main: `5f90f828a37e2430a54652a34471409a4c1e1fe0`.
- C4.10d resume run: [46343551887](https://github.com/kevsthabest/dynabook-agentd/actions/runs/46343551887), conclusion success.
- Evidence artifact: [15343705431](https://github.com/kevsthabest/dynabook-agentd/actions/runs/46343551887/artifacts/15343705431), 13,080 bytes, SHA256 `59363770a27310fc5f7814dc324645afd6ed804d02352c6815de293c06d24c31`.
- Source build #111 is pinned to commit `0f49677d51d6a55a26748e84e7822fe9d8fc9c18`, artifact `15343150547`.
- Resume used existing recovery state only: no CBSTART, no repeated Stage 5 recovery, no automatic reboot.
- MAPLOCAL v2 status 0; all seven PTEs valid: `F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617`.
- Provider/mapped socket state `30000829`, control `00000030`; OHCI revision `00000010`; VMM `00570005`.
- Full and single SREV remain `FFFFFFFF`; PCI status dwords unchanged at `A2100007 04900002 04800080 02900002`.
- Normal stop, reverse unload, PCI restoration and hardware restoration all verified. MMIO access remains unresolved.

## Historical implementation and Linux comparison

The integrated Ferric Drivers implementation is [`cardbus.rs`](../crates/gate1-svc/src/cardbus.rs) at current main commit `46572be17da3c3238f1ac6eee32938b937a04ab9`. After socket power-up it reasserts slot MEM0 base/limit and bridge command decode, then sets child BAR0 and memory decode. Its `reassert_stage5` repeats this setup. C4.10d recovery already applied the memory-only bridge/child setup before MAPLOCAL, so replaying it is not a new contrast.

The integrated initializer iterates both bridge functions and sets bridge command bits `0x0007`, including Bus Master Enable. The standalone initialization path also enables child command bits `0x0006`, including child Bus Master Enable. That behavior is outside the requested no-DMA qualification constraints and must not be copied into a diagnostic candidate.

The public Ferric Drivers tree inspected for the original note did not contain its cited Linux reference files. The Ferric-DOS checkout does contain the pinned `vendor/ref/linux-ath/pcmcia/yenta_socket.c` and `topic.h`, plus a local Toshiba ToPIC97 register specification. Linux `yenta_config_init` writes bridge BAR0 from `dev->resource[0]`, sets bridge command IO|MEMORY|MASTER|WAIT, and configures CardBus windows. `topic95_override` disables WBEN only for revisions <= 7; `topic97_override` only installs ZV handling for ToPIC97/100. The target revision is `0x32`, so the ToPIC95 WBEN workaround does not establish a new safe forwarding change for this controller.

The owner-provided Linux resource summary records ToPIC socket 0 as BAR1 at `0x10000000`, AR2413 BAR0 at `0x18000000`, and a CardBus window at `0x18000000-0x1BFFFFFF`. However, the Linux Yenta source maps `dev->resource[0]` and programs PCI BAR0. The raw `RESMAP.TXT` is retained outside the repository, so the BAR-index mismatch cannot be resolved from checked-in evidence. Do not treat these Linux addresses as a DOS candidate until the raw capture is reconciled and the applicable host-bridge window is established.

The same resource summary does not grant the DOS apertures `0xF7C00000-0xF7DFFFFF`. It explicitly says Linux ignored ACPI host bridge windows and used E820 reservations; the capture is not proof those DOS ranges are safe. This is a separate safety gate from the SREV diagnosis.

## Historical positive control and C4.11 decision

Ferric-DOS records a physical WPROBE pass at commit `30094b0` with SREV `0x78`, PHY ID `0x45`, EEPROM and MAC reads successful at child BAR `0xF7D00000`. A later full Wi-Fi silicon pass is recorded for commit `af1a0a5` on 2026-11-22. Therefore the latest `FFFFFFFF` observation does not by itself prove a permanent hardware or BAR-forwarding defect, and the old `30094b0` capture is not a sufficient source-level baseline for the later pass.

Before proposing another hardware write, correlate the exact source and artifact used for the later positive run with AgentD's current pinned build, and reconcile the BAR index and host-window evidence from raw RESMAP. The most useful next diagnostic is a read-only comparison of exact slot-0 bridge/child PCI configuration and SREV observations between a reproducible positive artifact and the current pinned artifact. Do not repeat old Stage-5 writes as the contrast.

No C4.11 physical order is justified yet. Any future order must use only an authorized slot-0 range, prove exact device and owned-state identity, keep bridge and child bus mastering off, avoid all sibling writes, capture before/active/after state, restore in reverse order, retain the interlock on any mismatch, and never reboot automatically.