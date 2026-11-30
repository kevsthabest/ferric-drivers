# C4.11 CardBus contrast and gate

Date: 2026-11-29 (America/Halifax)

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

## Historical implementation comparison

The integrated Ferric Drivers implementation is [`cardbus.rs`](../crates/gate1-svc/src/cardbus.rs) at current main commit `46572be17da3c3238f1ac6eee32938b937a04ab9`. After socket power-up it reasserts slot MEM0 base/limit and bridge command memory decode, then sets child BAR0 and child memory decode. Its `reassert_stage5` repeats that exact memory-only path. C4.10d Stage 5 recovery already applied this path before the final MAPLOCAL observation, so replaying it would not be a new contrast.

The integrated initializer also iterates both bridge functions and sets bridge command bits `0x0007`, including Bus Master Enable. That historical behavior is out of scope: no DMA/mastering and no sibling activation.

The integrated source cites Linux `yenta_socket.c` and `topic.h`, but those reference files are absent at their cited public-tree path in the inspected revision. Source comments describe ToPIC95 WBEN disabling only for revisions <= 7; the target bridge is identified as ToPIC100/revision `0x32`. No exact ToPIC100 forwarding/write-buffer behavior was established from available files. Do not change prefetch, WBEN, reset ordering, or other bridge-forwarding controls based on that inference.

## C4.11 decision

No hardware-writing C4.11 contrast is currently justified. The best apparent candidate, post-power slot0 MEM0 reassertion, is already covered by C4.10d and returned the same invalid SREV. A useful next step is to obtain the cited Linux reference sources and exact ToPIC100 documentation, then compare one slot0-only forwarding setting against captured baseline. Until then, keep the work read-only and do not submit a physical order.

Any later qualification order must retain exact device identity, owned-state checks, before/after snapshots, reverse-order cleanup, strict full restoration, interlock-on-failure, no bus mastering/DMA, no sibling bridge changes, and no automatic reboot.