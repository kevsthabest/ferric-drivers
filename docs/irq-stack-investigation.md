# IRQ-stack investigation: packet-driver fault on the DynaBook

Investigation only — source audit and fix design. No code was changed.
All `gate1-svc` citations are to `main`; the crate is byte-identical
between `main` and the VBE feature branches (verified by empty diff),
so line numbers hold across them.

## Evidence basis and status labels

Hardware evidence comes from the FRZ freeze-hunt evidence pack (rung
BATs and logs R0–R5, B5A–B5D, N0/N1, the N2 probe kit and its README,
and the pulled `netinit/` boot-file dossier). Source evidence comes
from this repo and from the E100PKT 0.3 source tree kept with the
win98 kit staging files (`dos/packet/e100pkt/source/e100pkt/`).

Every claim below is labelled:

- **proven-from-source** — read directly in source cited by file+line.
- **observed** — present in the hardware evidence pack.
- **inferred** — reasoned from source + observation; not directly read
  or measured anywhere.
- **unknown** — not determinable from the material available.

## Verdict summary

1. The Ferric IRQ-11 path (Jemm chain hook → `gate1_net_service` →
   upcall drain) runs on the **inherited Jemm monitor stack and never
   switches stacks** — unlike the audio path in the same hook and the
   USB/Wi-Fi V86 verbs, which do switch to private ring-0 stacks. The
   packet *API* path (INT 60h stub → INT F1h bridge) **does** switch,
   to a 192-byte stub-owned stack. (proven-from-source)
2. The faulting handler in the crash dumps is **E100PKT's real-mode
   ISR**, which never switches stacks and re-enables interrupts early,
   so it — and the client receiver it far-calls — executes entirely on
   whatever stack the interrupt reflection handed it, which the dumps
   show is a DOS STACKS pool buffer. (proven-from-source for the
   handler; observed for the pool stack)
3. A DPMI client is a necessary ingredient most plausibly because
   HDPMI's PM↔real-mode reflection is what routes the hardware IRQ
   onto a DOS-pool stack at all; with no DPMI client the same IRQ is
   delivered on the interrupted program's own stack and no pool buffer
   is consumed. (inferred — mechanism hypothesis, falsifier in Q2)
   **Superseded — see Reconciliation (2026-11-30, evening), point
   4: the crash class has since fired under pure AGENTD service
   with no DPMI client and no NETINIT, so "DPMI client necessary"
   is refuted. HDPMI reflection stands as one route onto the pool
   stack among others; NETINIT remains accelerant only.**
4. The DOS chat's stack-exhaustion reading is **consistent with the
   dose-response but not proven** (**the dose-response leg is
   superseded — Reconciliation point 6: the completed series shows
   no dose-response, and exhaustion stands as one candidate among
   others**). One evidence-pack result (N2A:
   fault with IRQ 11 masked at the PIC) was originally read here as
   contradicting its strong form; **that reading is down-weighted —
   see Reconciliation point 3: HDPMI32I manages the physical PIC at
   client init, so the DOS-set mask likely did not survive into the
   benchmark run, and N2A is weak evidence, not a clean
   discriminator.** A second candidate mechanism — bus-master DMA
   writing where it should not, producing wild execution that merely
   *ends* in a #SS — was discriminated by N2D, which **has now run**
   (it was still queued when this report was drafted): the fault
   recurred with bus-mastering disabled post-bring-up, acquitting
   steady-state bus-master DMA as the trigger, with the caveats
   recorded in Reconciliation point 1.
5. A Ferric-side private stack for the net hook branch is worth doing
   on the established in-repo pattern, but it **cannot by itself cure
   the observed fault**, whose handler is E100PKT's. The cure
   candidates are: a private-stack patch to E100PKT's `hw_int`, DOS
   STACKS sizing as margin (**weakened — point 6: the completed
   dose series shows no dose-response**), and a VDMAD identity check in
   `gate1_net_init` — the last retained as hygiene after N2D/N2E
   weakened the DMA theories (Reconciliation points 1–2), not as a
   cure branch.

---

## Q1 — Stack discipline of the Ferric Ethernet IRQ path

### The full path, hop by hop

**Hop 0 — install (context for everything below).**
NETINIT.COM (crates/gate1-svc/asm/netinit.asm) allocates the 16 KiB
DMA block (1024 paragraphs) and the stub block with INT 21h AH=48h,
asks the JLM to copy the stub in (API AX=0005h), records the incumbent
INT 60h vector (AX=0007h), brings the NIC up (AX=0006h), points
INT 60h at the stub, and exits via INT 21h AH=31h (TSR). The bring-up
proc `_v86_net_init_call` (asm/jlm_stub.asm:502) calls
`gate1_net_init` (src/lib.rs:4048) **on the inherited Jemm monitor
stack, with no stack switch** (jlm_stub.asm:517-519).

`gate1_net_init` programs the 82550 entirely from ring 0: it locks the
DMA block through VDMAD (lib.rs:4054-4057), zeroes it, loads CU/RU
bases, configures, issues **RUC_START** (lib.rs, stage 4 — the receive
unit runs autonomously from this moment), unmasks device interrupts,
and unmasks IRQ 11 at the slave PIC (lib.rs:4112-4127).
(proven-from-source)

**Hop 1 — hardware IRQ 11 → Jemm.**
The CPU takes IRQ 11 (slave PIC vector 0x73). Jemm's V86 monitor
fields it and calls the chain hooks registered with
`Hook_V86_Int_Chain`. Hook procs run in ring 0 with IF=0 on what the
stub source itself calls the **"Jemm monitor ESP"** (jlm_stub.asm:676,
comment in `_v86_usb_init`: "save Jemm monitor ESP"). The Ferric hook
is `_irq11_hookproc` (jlm_stub.asm:1705). (proven-from-source that the
code names and treats the entry stack as Jemm's monitor stack; the
monitor stack's size and provisioning are Jemm-internal — unknown
from this repo.)

**Hop 2 — the hook's three branches.**
`_irq11_hookproc` opens with `pushad` (32 bytes) on the monitor stack
(jlm_stub.asm:1705-1706), then:

- **Audio (M5451) branch — switches stacks.** It saves ESP, switches
  to `audio_r0_stack_top`, and calls `gate1_audio_irq11` there
  (jlm_stub.asm:1708-1713). `audio_r0_stack` is a 2048-byte private
  ring-0 stack (jlm_stub.asm:236-238). If the M5451 owned the IRQ, the
  hook sends EOI to both PICs and returns CF=0 (claimed)
  (jlm_stub.asm:1720-1727).
- **Net (82550/Wi-Fi) branch — does NOT switch stacks.**
  `call gate1_net_service` (jlm_stub.asm:1737) and
  `call _net_drain_upcalls` (jlm_stub.asm:1739) both execute on the
  Jemm monitor stack, on top of the entry `pushad`. This is the one
  hardware path in the hook with no private stack.
- **Chain branch.** If neither device owned the IRQ, the hook calls
  the Gate 1 telemetry ISR `gate1_irq11_isr` (lib.rs:1530 — O(1)
  ring-buffer bookkeeping only) and returns CF=1 (chain)
  (jlm_stub.asm:1753-1764). The chained real-mode IVT 0x73 handler —
  never the hook — then owns delivery and EOI on this path.

**Hop 3 — `gate1_net_service` (lib.rs:4154).**
Reads the SCB Stat/Ack byte; 0x00/0xFF means "not ours" → return 0
(chain). Otherwise it writes the byte back (device acknowledge),
accounts TX completion, and arms the drain by setting `svc_budget`
(RFD_COUNT = 8 for an FR interrupt, lib.rs:4188-4190). Shallow call
graph, no buffers on the stack; the frame data never passes through
the stack (DMA block → client buffer copies are memory-to-memory,
lib.rs:4394-4408). (proven-from-source)

**Hop 4 — the upcall drain (jlm_stub.asm:1771).**
`_net_drain_upcalls` loops over `gate1_net_upcall_next`
(lib.rs:4239) / `gate1_net_upcall_after` (lib.rs:4359), and for each
pending frame nest-executes the registered client receiver through
Jemm (`VMM_BEGIN_NEST_EXEC` / `VMM_SIMULATE_FAR_CALL` /
`VMM_RESUME_EXEC`), saving and restoring the full 19-dword client
register block to a **static** buffer (`net_saved_client`,
jlm_stub.asm:208-209) around the nest — not to the stack. The
receiver itself executes as V86 client code on the client context
Jemm sets up for the nest, i.e. not on the monitor stack either.
Iterations are sequential (budget ≤ 8 frames Ethernet, ≤ 24 Wi-Fi),
so drain depth does not grow with frame count.
(proven-from-source)

**Re-entrancy on this path.** A cell `net_in_upcall` guards the
drain: a nested entry returns immediately (jlm_stub.asm:1772-1774).
The guard exists because `VMM_RESUME_EXEC` can run the receiver with
IF=1, so a fresh IRQ 11 can be fielded mid-drain. That nested hook
entry re-runs `pushad` + `gate1_net_service` (the device ack was
already consumed, so it normally returns 0 and chains) but cannot
re-enter the drain. Worst-case Ferric ring-0 stack depth is therefore
about two hook frames plus service/drain frames — estimated from the
call structure at well under 1 KiB (inferred; Rust frame sizes are
not contractually bounded, which matters for Q4 sizing). EOI on the
claimed path is deliberately withheld until **after** the drain, then
sent slave-then-master and the hook returns CF=0
(jlm_stub.asm:1743-1752), specifically so the BIOS default INT 73h
handler cannot re-mask IRQ 11. Because IRQ 11 is level-triggered, any
device still asserting after EOI immediately re-raises the line and
takes the hook again — sequentially, not nested inside the EOI'd
frame. (proven-from-source)

**The second entry into the same service code.** When a PM32 client
is running, HDPMI reflects IRQ 11 to a real-mode IVT 0x73 ISR, which
may call back into the JLM through V86 API AX=0x0029
(`_v86_audio_irq11`, jlm_stub.asm:1329). That proc switches to the
audio stack for `gate1_audio_irq11` (jlm_stub.asm:1337-1341), then
**restores the monitor stack and calls `gate1_net_service` on it**
(jlm_stub.asm:1353-1354) — the same no-switch discipline for net.
The real-mode ISR that made this call (in the crash context,
E100PKT's) is meanwhile sitting on its reflection stack; the JLM side
of this hop does not touch that stack. (proven-from-source)

**Hop 5 — the packet API path (for contrast).**
Client → INT 60h vector → the real-mode stub
(asm/pktstub.asm `dispatch`, :55) → INT F1h → `_pkt_hookproc`
(jlm_stub.asm:1966) → `gate1_net_api` (lib.rs:4516). The stub
**switches stacks before bridging**: it saves the caller's SS:SP,
switches to its own segment with a *persistent* stack pointer
(`stub_sp`, pktstub.asm:58-59), so a dispatch nested inside a receive
upcall stacks below the outer frame instead of restarting at the top
(pktstub.asm:22-29, the header's save-discipline note). Its private
stack is **192 bytes** (pktstub.asm:88-89) — enough because the
bridge call is one level deep and the JLM side works on the client
register block, not the stack. `_pkt_hookproc` itself does
`pushad`/`push ebp` on the monitor stack and calls
`gate1_net_api` there with no further switch (jlm_stub.asm:1966-1972)
— acceptable there because that path is client-called, not
interrupt-driven, and runs under the stub's stack discipline on the
real-mode side. (proven-from-source)

### Q1 verdict

| Hop | Stack in use | Switches? |
|---|---|---|
| NETINIT bring-up (`gate1_net_init`) | Jemm monitor | No |
| IRQ hook — audio branch | `audio_r0_stack` (2 KiB, private) | **Yes** (jlm_stub.asm:1710) |
| IRQ hook — net branch (`gate1_net_service` + drain) | Jemm monitor | **No** |
| IRQ hook — chain/telemetry | Jemm monitor | No (trivial depth) |
| AX=0x0029 reflection service — audio | `audio_r0_stack` | Yes |
| AX=0x0029 reflection service — net | Jemm monitor | **No** |
| INT 60h API (stub side) | Stub's own stack (192 B, persistent SP) | **Yes** (pktstub.asm:58) |
| INT F1h bridge (`gate1_net_api`) | Jemm monitor | No |
| USB / Wi-Fi-connect V86 verbs | `wifi_r0_stack` (8 KiB, private) | Yes (jlm_stub.asm:232-234, :608, :673+) |

The codebase's own established discipline is "deep or
hardware-touching ring-0 work gets a private stack" — the net IRQ
branch is the outlier. But note what the outlier runs on: **Jemm's
monitor stack, not the DOS STACKS pool.** Nothing in the Ferric IRQ
path executes on a DOS pool stack. That distinction decides where
the fix for the observed fault can and cannot live (Q4).

One documentation divergence worth recording: the architecture
comment at lib.rs:3279-3312 still describes the hook as "do bounded
work … and still chain: the handlers behind us own the PIC EOI
path", while the implementation claims the interrupt and EOIs from
the hook when the 82550 owns it (jlm_stub.asm:1743-1752;
`gate1_net_service`'s own doc comment at lib.rs:4145-4153 describes
the implemented behaviour correctly). The comment is stale, the code
is self-consistent.

---

## Q2 — Why a DPMI client is a necessary ingredient

> **Status after the evening reconciliation (2026-11-30):** the
> "necessary ingredient" claim in this section's title is
> **refuted** — see Reconciliation point 4. The section is retained
> as the record of the hypothesis and its reasoning; the restated
> mechanism is in the Reconciliation section. Read the falsifiers
> below with that outcome in mind: falsifier 1's condition has
> effectively been met in a stronger form (no DPMI client, no
> NETINIT, pure AGENTD service).

### What has to happen for the fault to occur

The dumps show the faulting context as a **real-mode packet-driver
ISR executing on a DOS STACKS pool stack** (SS = pool segment 03A9,
SP at/past the pool's end; observed). For a hardware IRQ to be
delivered to a real-mode handler *on a pool stack*, something must
substitute a DOS-provided stack for the interrupted context's own
stack. That substitution is exactly what DPMI reflection does:

- With **no DPMI client running**, the interrupted context is V86
  real-mode code. Jemm fields IRQ 11, runs the chain hooks, and on
  the chain path simulates the interrupt into the V86 client — the
  handler is entered on the interrupted program's own SS:SP. No pool
  buffer is allocated, so there is nothing to exhaust. This matches
  the observed 190 s clean run of real-mode DOS + NETINIT + live LAN
  traffic, and the clean R0–R4 ladder (37 launches) in which the
  residents were present but each launch's DPMI client is the new
  variable R5/B5A add traffic coupling to. (mechanism inferred;
  premises observed)
- With **HDPMI32I hosting a PM32 client** (the FLTK benchmark), the
  CPU is in protected mode when IRQ 11 fires. The DPMI host must
  reflect the interrupt to the real-mode handler; a real-mode handler
  cannot run on the PM client's stack, so the reflection supplies a
  real-mode stack — in this environment, a buffer from the DOS
  STACKS pool. Every reflected IRQ then consumes pool resources, and
  the handler's own consumption (Q3) plus interrupt nesting while it
  runs with IF=1 draws against a 256-byte (STACKS=9,256) or 512-byte
  (16,512 / 64,512) per-level buffer. Launch time is the worst moment
  because client start-up is reflection-dense (mode transitions,
  DPMI service calls bouncing through real mode, hook installation),
  which is consistent with faults clustering on launch 1 (and, at
  larger pool sizes, merely shifting later — launches 1–2 clean, 3
  fatal in the rig at 16,512; observed). **(The "shifting later"
  reading is superseded — Reconciliation point 6: at 64,512 the
  fault returned to launch 1; the 16,512 launch-3 deaths were
  variance, not dose.)**

NETINIT's role as accelerant also reads naturally off the source:
before NETINIT, IRQ 11 is masked at the PIC and the 82550's receive
unit is stopped, so the shared line is quiet except for audio. After
`gate1_net_init`, the line is unmasked (lib.rs:4112-4127), the RU
DMAs every received frame autonomously, and AGENTD's own session
traffic plus LAN broadcasts generate a steady IRQ-11 rate on the
*82550 Ferric services first* — each Ferric claim is one fewer
delivery to the chained handler, but each pass through the hook is
also one more reflection cycle in the system while a DPMI client is
up. (inferred)

### Falsifiers

The hypothesis dies if any of these is observed:

1. The same #SS signature with **no DPMI host loaded at all** —
   e.g. a real-mode packet client under NETINIT + E100PKT with heavy
   LAN traffic. (The 190 s clean run already leans the other way but
   was low-rate; a high-rate AGENTD-style churn soak is the sharp
   version — see queued repros.) **Met in substance 2026-11-30
   20:20, in a stronger form than specified — no NETINIT either;
   see Reconciliation point 4.**
2. Instrumentation (Q5) showing the faulting handler was entered
   with a **healthy** entry SP — i.e. the stack was fine at entry and
   the failure develops inside the handler or arrives by wild
   control flow instead (that outcome would convict the Q3/DMA
   alternative below).
3. A fault in a boot with the Ferric hook entirely absent (no
   FERRIC.JLM) but E100PKT + DPMI client + traffic present, at the
   default pool size — that would show the pool/reflection mechanism
   is sufficient without any Ferric participation, demoting NETINIT
   from accelerant to bystander. (Partial evidence already exists:
   the crash with E100PKT alone + a DPMI client starting, observed.)

### The standing alternative the hypothesis must beat

The evidence pack's own later rungs keep a second mechanism alive:
**wild execution ending in a #SS**, most plausibly from bus-master
DMA writing outside its block. Three pack observations point at it:
N2A faulted with IRQ 11 **masked at the PIC** — on its face, the
IRQ-11 handlers cannot be entered at all in that rung, yet the fault
recurred at the same handler offset (**down-weighted in the evening
reconciliation, point 3: MASK11.COM sets the mask from DOS, but
HDPMI32I manages the physical PIC at client init, so the mask likely
did not survive into the benchmark run — N2A is weak evidence, not a
clean discriminator; the varying-EIP observation below stands on its
own**); the fault EIP **varies** (0254/025A) while the
executed bytes are constant, which the N2 README itself reads as "a
repeating data pattern is being executed"; and the same byte sequence
appears at two unrelated CS values (0408, just past the STACKS pool;
04D8, inside E100PKT). A repeating pattern at several addresses is
what frame payload (broadcast padding is literally a repeated byte)
looks like when control flow lands in it; the slide ends when a
PUSHAD in the pattern meets a bad stack and raises #SS. Under this
reading the pool segment in SS is where the *interrupted* context
lived, not a resource that was exhausted. (inferred from observed
pack data)

One source fact gives this alternative a concrete Ferric-side
precondition to check: `gate1_net_init` accepts **whatever physical
base VDMAD returns** for the DMA block (lib.rs:4054-4057) and
programs the device with it, while the CPU accesses the block
through its linear address. The resident-service DMA path in the
same file is stricter — it refuses unless the returned physical base
equals the requested address (lib.rs:1505-1511). If on this machine
VDMAD ever returns phys ≠ lin for the 82550 block (Jemm paging
making the DOS block non-identity), the NIC would DMA frames to a
physical page the CPU does not see as the block — functional RX
failure at minimum, and corruption of whatever owns that page at
worst. Whether phys == lin on the DynaBook was **unknown** when
this was drafted; the freeze investigation's N2E rung has since
settled it for the NETINIT bring-up on this machine — identity
mapping, faithfully used (Reconciliation point 2). The code
asymmetry stands as hygiene, not as this fault's mechanism. Note
this precondition
would also have to explain why wired Ethernet demonstrably works in
option 5 — working RX suggests phys == lin in the common case, so
if DMA is the culprit it is more likely an overrun/edge case than a
wholesale alias. (proven-from-source for the code asymmetry;
inferred for everything else)

---

## Q3 — E100PKT comparison

The handover assumed E100PKT's source was unavailable. It is in the
workspace (win98 kit staging, `dos/packet/e100pkt/source/e100pkt/`,
the 0.3 source tree), so this section is **proven-from-source**, with
one caveat: the pack carries no on-machine hash for E100PKT.COM, so
identity between this source and the on-machine binary rests on the
DOS chat's version identification plus the byte-level match below.
The workspace binary hashes to `bd4d6ad6…`.

Its hardware ISR is `hw_int` (_hw_int.asm:25-65):

- **First instruction is `pushad`** (:26) — on the interrupted
  context's stack. There is **no stack switch anywhere in the
  handler**, nor in `handle_fr` / `call_receiver` (_fr.asm).
- The next instructions are the crash bytes, verbatim:
  `db 0xba` + self-patched immediate (:29-30, the SCB ack port,
  0xEB41 on the DynaBook = I/O base 0xEB40 + 1), `in al, dx` (:31),
  `out dx, al` (:32), `cbw` (:33) → `66 60 BA 41 EB EC EE 98`. The
  dump's byte string is this handler's head with the port patched
  in, at file offset 0x25A/0x15A depending on load base.
- It acknowledges the PIC (:38-42) and executes **`sti` at :43** —
  interrupts are re-enabled *before* the receive work. Any IRQ
  (timer, a re-raised IRQ 11, audio) then nests **on the same
  stack**, inside the handler.
- `handle_fr` (:54) walks the RFD ring, then `call_receiver`
  (_fr.asm:69-86) **far-calls the client's registered receiver
  twice** (phase 0 buffer request, phase 1 delivery) — the comment
  at _fr.asm:76 notes the receiver runs with interrupts enabled.
  The receiver is the network stack's code (AGENTD's mTCP
  receiver): its depth is not bounded by anything in E100PKT.
- The not-ours path restores with `popad` and far-jumps to the
  previous handler (_hw_int.asm:62-65) — also on the entry stack.

Per-entry stack consumption, estimated from the source structure:
interrupt/reflection frame + `pushad` (32 B) + handler locals and
call chain (`handle_fr` → `find_matching_handle` / `call_receiver`)
+ **two receiver invocations of arbitrary depth** + one full nested
repetition of all of the above for every interrupt that lands while
`sti` is in effect. A conservative floor is several hundred bytes
per level with a real receiver; two nested levels do not fit a
256-byte pool buffer and can pressure a 512-byte one. (inferred
from proven-from-source structure)

**Comparison conclusion.** The two packet drivers made opposite
choices. Ferric's real-mode stub switches to a private stack for the
API path and its IRQ work runs on the Jemm monitor stack; E100PKT
runs its entire IRQ path — including unbounded client receiver
upcalls with interrupts on — on borrowed stack. The observed fault
is in E100PKT's handler, on a DOS pool stack, in a configuration
where E100PKT serves AGENTD. Therefore:

- A Ferric-side fix alone cannot cure the observed fault; Ferric
  code is not on the faulting stack at all.
- The borrowed-stack exposure is E100PKT's design, so the direct
  cure is E100PKT-side (Q4-B) or DOS-config-side (STACKS margin,
  which the dose-response shows buys probability, not immunity
  (**superseded — Reconciliation point 6: the completed series
  shows no dose-response; sizing bought nothing measurable**):
  deterministic launch-1 deaths at 9,256/default; launches 1–2
  clean, 3 fatal in the rig at 16,512; a launch-1 death in the
  native boot at the same 16,512 — margin/luck, not a threshold;
  observed).
- Ferric's contribution to the fault is environmental, not
  stack-mechanical: NETINIT unmasks IRQ 11, starts autonomous RX
  DMA, and puts the Ferric hook in front of every IRQ 11 — raising
  the interrupt/reflection rate the borrowed-stack handler must
  survive while a DPMI client is running.

---

## Q4 — Fix design

### A. Ferric hook: give the net branch a private stack (defensive)

Worth doing on the codebase's own precedent (audio branch, USB
verbs), to remove Ferric's IRQ work from the shared monitor stack
and bound it — with the explicit caveat from Q1/Q3 that this does
**not** address the observed fault's stack.

- **Where:** in `_irq11_hookproc`, wrap the net branch exactly as
  the audio branch is wrapped (jlm_stub.asm:1708-1713 pattern):
  save ESP, switch to a new `net_r0_stack_top`, call
  `gate1_net_service` + `_net_drain_upcalls`, restore ESP **before**
  the EOI/claim sequence at jlm_stub.asm:1743-1752 so the
  `popad`/return path is byte-identical to today. Apply the same
  wrap to the `gate1_net_service` call in `_v86_audio_irq11`
  (jlm_stub.asm:1353-1354), which today runs on the restored monitor
  stack.
- **Size:** 8 KiB, matching `wifi_r0_stack` (jlm_stub.asm:232-234).
  Arithmetic: entry `pushad` 32 B + service frame (shallow, no
  stack buffers — Q1 hop 3) + drain loop frames (sequential, not
  cumulative) + one nested hook level (below) ≈ well under 1 KiB
  estimated; 8 KiB is ~8× headroom and matches the existing
  precedent for "hardware-touching ring-0 work". Cost: 8 KiB of JLM
  BSS.
- **Re-entrancy rule (the part the audio precedent gets away with
  and net cannot copy blindly):** the audio switch restarts ESP at
  `stack_top` unconditionally; a nested entry would clobber the
  outer frame's saved-ESP slot. For net, use the pktstub discipline
  instead (pktstub.asm:58-59): a persistent saved-ESP cell plus a
  busy flag. If a nested hook entry finds the net stack busy (only
  reachable via the IF=1 receiver nest), it must **not** switch and
  must **not** drain (the drain is already guarded by
  `net_in_upcall`); it runs the shallow service-only path on the
  inherited stack and chains/claims as today. First entry switches;
  the cell is released only by the entry that took it.
- **EOI ordering:** unchanged. The switch wraps service+drain only;
  EOI still happens after the drain completes, on the restored
  monitor stack, in the existing slave-then-master order. Nothing
  in the design may move EOI earlier: the post-EOI level-triggered
  re-raise is what services the other devices sharing the line.

### B. E100PKT `hw_int`: private stack (the direct cure candidate)

Design only — E100PKT is not this repo's code; its source is
available to the DOS side. Mirror pktstub's proven discipline
inside `hw_int`:

- At entry, before `pushad`: save SS:SP into two resident cells in
  E100PKT's own data, switch SS:SP to a **persistent** stack pointer
  cell over a ~1 KiB stack reserved in the driver's resident block.
  Persistent SP (not reset-to-top) is mandatory because `hw_int`
  executes `sti` at :43 — a nested entry must stack *below* the
  outer frame, exactly the pktstub nesting argument
  (pktstub.asm:22-29).
- Sizing: per-level consumption estimated in Q3 at several hundred
  bytes with a real receiver; 1 KiB per level × realistic nesting
  of 2–3 levels (handler → receiver → one nested IRQ) → a 2 KiB
  resident stack gives margin comparable to the audio precedent.
  This also caps the damage of a pathological receiver: it can only
  exhaust E100PKT's own stack, not the DOS pool's.
- Exits: the handled path restores SS:SP after `popad`, before
  `iret`. The `.notus` chain path (_hw_int.asm:62-65) must restore
  SS:SP **before** the far jump: the interrupt frame the previous
  handler expects lives on the entry stack, so the switch must be
  fully unwound first — the jump target then sees a stack identical
  to an unpatched entry.
- The self-patched port immediates (:29-30, :40-41) are untouched;
  the patch adds a fixed prologue/epilogue around the existing body.

### C. DOS configuration (margin, already in motion)

STACKS sizing stays as probabilistic margin — the dose-response
(9,256 → 16,512 → pending 64,512) is real but buys launch count, not
immunity (observed, including the native-boot launch-1 death at
16,512). **(Superseded — Reconciliation point 6: the 64,512 point
has landed, the fault recurred on launch 1, and the dose-response
is not real; sizing is retained only as margin with no measured
benefit, not as a mechanism-linked mitigation.)** The machine-side mitigation already landed (NETINIT
removed from option 1's START.BAT, backup START.BK7) removes the
accelerant from the daily profile and is consistent with everything
above; it costs option 1 its Ferric wired Ethernet and leaves Wi-Fi
unaffected (observed).

### D. VDMAD identity check (hygiene; no longer a live cure branch)

> **Status after the evening reconciliation:** this item was
> drafted as "If N2D convicts DMA". N2D ran and faulted with
> bus-mastering disabled post-bring-up (point 1), and N2E/N2F
> showed identity phys/lin mapping on this machine (point 2). The
> conviction branch is therefore **not** the cure path for the
> observed fault. The check below is retained as hygiene — the code
> asymmetry it closes is real — and the diagnostics export remains
> useful. The original design text follows.

If DMA were convicted, neither stack fix would be the cure, and the
Ferric-side fix would be in
`gate1_net_init`: refuse bring-up (or re-pin and retry) when
`vdmad_lock_dma_region` returns a physical base different from the
block's linear address for the 82550 — importing the strictness the
resident-service DMA path already applies (lib.rs:1505-1511) — and
export the phys/lin pair in diagnostics (Q5 item 2) so the refusal
is observable rather than silent. An RU-overrun variant would
instead be addressed by the tail canary (Q5 item 3) plus ring
bounds hardening in `net_recycle_rfd` (lib.rs:4199).

---

## Q5 — Instrumentation design (small patches, design only)

Goal: let the AGENTD rig read, after each rung, the three numbers
that discriminate the candidate mechanisms. All Ferric-side items
ride existing surfaces: the stub's data area, `NetState`, and the
`net_diag_counts` pattern (lib.rs:3625-3628) that diagnostic
clients already consume.

1. **Hook stack watermark + re-entry counter (Ferric).**
   Three cells in the stub data area beside `net_in_upcall`:
   `net_irq_esp_min` (init 0xFFFFFFFF), `net_irq_entries`,
   `net_irq_reentries`. In `_irq11_hookproc`, sample ESP after the
   entry `pushad` and again just before `_net_drain_upcalls`; keep
   the minimum. Increment `net_irq_reentries` when an entry finds a
   busy cell (the Q4-A busy flag; until that lands, `net_in_upcall`
   serves as the busy witness). Expose via one new FFI getter next
   to `net_diag_counts`. ~10 instructions of asm, 12 bytes of data,
   one small Rust fn. *Discriminates:* if Ferric's own stack use is
   ever deep or re-entrant beyond design, the watermark shows it —
   and a clean watermark across a faulting run exonerates the
   Ferric stack conclusively.
2. **DMA identity readout (Ferric).** Extend the same diag tuple
   with `st.dma_phys` and `st.dma_lin` (both already in `NetState`;
   zero new state). One read per boot settles whether VDMAD aliased
   the 82550 block — the precondition of the DMA mechanism in Q2.
   (For the NETINIT bring-up on this machine the question has since
   been settled by other means — identity mapping, per N2E;
   Reconciliation point 2. The readout remains the cheap way to
   re-check other boots and paths.)
3. **DMA tail canary (Ferric).** At the end of `gate1_net_init`'s
   zeroing pass, write a 32-bit signature at DMA offset 16380 (past
   STATS_OFF's counters, outside every descriptor — layout at
   lib.rs:3395-3403). In `gate1_net_service`, compare one
   `dma_r32` per invocation and count mismatches in a `NetState`
   cell exported with item 2's tuple. *Detects:* device writes
   overrunning the ring into the block tail. *Explicitly does not
   detect:* wrong-base writes (they never touch the block) — that
   is item 2's job.
4. **Handler-entry stack logger (E100PKT-side, design only).**
   The decisive measurement for the exhaustion hypothesis is
   E100PKT's entry SS:SP distribution. Smallest rig-owned form,
   following the N2 kit's own probe pattern (MASK11/ALLOCTSR): a
   tiny INT 73h front-end TSR that appends (SS, SP, sequence) to a
   64-entry ring in its own segment and chains to E100PKT. After a
   faulting run the ring shows whether entries were already at the
   pool bottom (exhaustion) or healthy (wild-execution
   alternative). Owned by the DOS rig; noted here because items 1–3
   cannot substitute for it.

---

## Where the evidence pack contradicts the handover's framing

1. **"The handler is entered with the pool exhausted" is stated as
   established; the pack's later rungs do not support the strong
   form.** N2A faulted with IRQ 11 masked at the PIC, where no
   IRQ-11 handler entry can occur at all (**this leg is
   down-weighted in the evening reconciliation, point 3 — the
   DOS-set mask likely did not survive HDPMI32I's client init**);
   fault EIP varies while
   bytes stay constant; the same bytes appear at two unrelated CS
   values. Exhaustion remains viable for the unmasked dumps, but
   the pack's own N2 README has already moved to "a repeating data
   pattern is being executed". This report therefore treats
   exhaustion as a hypothesis with a falsifier (Q2), not a premise.
2. **The DPMITEST evidence is void.** The handover cites "plain
   DPMI churn (DPMITEST x3 under NETINIT) is stable"; the pack's N0
   rung shows DPMITEST dying alone, without NETINIT, from its own
   `__dpmi_int` 0401h call (exception 06, a different signature),
   and the N1 rung is marked void in the pack itself. The
   "DPMI client necessary" claim rests on the FLTK launches and the
   post-FLTK AGENTD crash only — still suggestive, but thinner than
   stated.
3. **E100PKT's source is available** (win98 kit staging), contrary
   to the handover's assumption. Q3 is accordingly
   proven-from-source rather than byte-level inference. Caveat: no
   on-machine hash for E100PKT.COM exists in the pack.
4. **B5A's composition.** B5A.BAT as kitted loads NETINIT alone; the
   "R4 stack" beneath it is the rig's option-5 boot state (AGENTD +
   E100PKT resident), not lines in the BAT. The minimal repro is
   therefore "AGENTD profile + NETINIT + DPMI benchmark launch",
   which is also exactly the configuration in which E100PKT is
   resident and serving — a fact the stack reading of the fault
   depends on.
5. **Dose-response is margin, not threshold.** The follow-up data
   (native-boot N4B dead on launch 1 at STACKS=16,512; rig B5A
   surviving two launches and dying on the third at the same
   setting, vs deterministic launch-1 deaths at 9,256) sharpens
   rather than contradicts the handover — recorded here because it
   rules out "16,512 fixed it" as a stopping point.
   **The series is now complete and the framing is superseded —
   Reconciliation point 6: at 64,512 the fault died on launch 1,
   so there is no dose-response; the launch-3 deaths at 16,512
   were variance.**

## Queued repros for the DOS rig

- **N2D — RAN 2026-11-30 ~19:04 (before this report was drafted;
  the first version described it as queued — corrected here):**
  NETINIT + NICSTOP (PCI Bus Master Enable cleared on the 82550) +
  benchmark → **faulted on launch 1**, identical signature.
  Steady-state bus-master DMA is acquitted as the trigger. Caveats:
  NICSTOP's before/after PCI command word scrolled off uncaptured
  (only its DONE marker is proven — the bit flip itself is
  unverified), and bus-mastering was disabled only after bring-up,
  so DMA during `gate1_net_init` itself remains untouched by this
  rung. See Reconciliation point 1.
- **STACKS=64,512 dose point — RAN 2026-11-30 (evening):** B5A
  at 64,512 in profile 5 → **faulted on launch 1** (B5A6.LOG stops
  at L1 START; first CSV 0 bytes; the P4 prefix passed clean
  first). The run was end-to-end self-driven via AGENTD
  (MENUDEFAULT parked at 5, CONFIG.BK10; restored to 1,3
  afterwards, CONFIG.SYS byte-identical to the backup). This is
  the launch-1 death this entry said would badly wound the
  pure-exhaustion reading. See Reconciliation point 6.
- **High-rate no-DPMI soak:** real-mode packet client + NETINIT +
  AGENTD-style PUT/GET churn at the highest frame rate the rig can
  drive, ≥ 10 minutes. The low-rate 190 s version was clean; the
  high-rate version is falsifier 1 in Q2.
- **Post-instrumentation B5A:** with Q5 items 1–2 readable, one
  faulting run yields the Ferric watermark (exonerate/convict
  Ferric stack use) and the phys/lin pair (DMA precondition) in a
  single fetch.

## Open unknowns

- Jemm monitor stack size/provisioning, and HDPMI32I's reflection
  stack selection rules — both external to this repo; the Q2
  mechanism assigns them roles that only Q5 item 4 can verify
  directly.
- Whether VDMAD returns phys == lin for the 82550 block on the
  DynaBook — **settled since drafting for the NETINIT bring-up:
  identity mapping on this machine (N2E; Reconciliation point 2).**
  The Q5 item 2 readout remains the way to re-check other boots.
- The AGENTD/mTCP receiver's worst-case stack depth under
  E100PKT's upcalls — relevant to Q4-B sizing; the 2 KiB proposal
  carries margin for it but it has not been measured.
- What fills the memory the wild-execution reading slides through
  (frame payload is the candidate; the pack's memory snapshots in
  the N2 kit may already answer this and were outside this audit's
  source scope).

---

## Reconciliation (2026-11-30, evening)

Addendum reconciling this report with the freeze investigation's
later rungs, and with one occurrence that postdates the report.
The rung-by-rung primary evidence lives in the freeze
investigation's notes (`~/memory/2026-11-30.md`); this section
records only what changes here, and the affected conclusions above
are marked in place rather than silently rewritten.

### 1. N2D already ran — steady-state bus-master DMA acquitted

N2D ran at ~19:04 AST, **before this report was written**; the
report described it as queued, which is corrected above (Verdict
4, Q4-D, Queued repros). Composition: R4 prefix + NETINIT +
NICSTOP.COM (clears PCI Bus Master Enable on the 82550
post-bring-up) + benchmark → **faulted on launch 1**, identical
signature (exception 0C, the handler bytes, SS:ESP=03A9:0000000A).
Steady-state bus-master DMA is acquitted as the trigger. Caveats on
record: NICSTOP's before/after PCI command word scrolled off
uncaptured — only its DONE marker is proven, so the bit flip itself
is unverified — and bus-mastering was disabled only after bring-up,
so DMA during `gate1_net_init` itself remains untouched by this
rung.

### 2. N2E/N2F weaken the VDMAD phys-base theory on this machine

The freeze investigation's MEMDMP pair around NETINIT (N2E) shows
the RFD ring self-consistent — 8 RFDs at 0x610 stride from 0x3A1A0 —
and **every programmed physical address equals the linear address**:
VDMAD reported identity mapping and the JLM used it faithfully.
The code-level asymmetry this report flagged (`gate1_net_init`
accepts any phys base, lib.rs:4054-4057, vs the resident-service
path refusing phys ≠ lin, lib.rs:1505-1511) stands as hygiene only;
wrong-base DMA is not what fired here. The N2F low-memory diff was
nearly clean — 296 bytes: the designed INT 60h swing plus tick/DOS
churn — so bring-up writes nothing outside its own blocks in the
first 320 KB. Fix-design item D is adjusted accordingly above.

### 3. N2A down-weighted

MASK11.COM sets the PIC mask from DOS before the launches, but
HDPMI32I manages the physical PIC at client init, so the mask
likely did not survive into the benchmark run. N2A is therefore
**weak evidence, not a clean discriminator**, and the "N2A
undercuts the strong exhaustion claim" argument is re-weighted
wherever it appears above (Verdict 4, Q2, contradictions item 1).
The varying-EIP/same-bytes observation itself stays on record — it
no longer leans on N2A's mask premise.

### 4. New occurrence (2026-11-30 20:20 AST) — "DPMI client necessary" refuted

A crash during **pure AGENTD service** — a staging PUT of N3D.BAT,
minutes after a clean N3D run. No benchmark, no NETINIT, no DPMI
client; nothing executing but the daemon. Exception 0C at
CS:EIP=04D8:0000025A (E100PKT's own segment), SS:ESP=03A9:0000000A,
same handler bytes. This is the third no-NETINIT occurrence, after
the 18:52 post-N2B fetch crash and the 20:09 N3C DT1 crash.

Consequence: the "DPMI client is a necessary ingredient" element
of the Q2 mechanism hypothesis is **refuted** — the crash class
fires under sustained INT 21h / IRQ-11 service alone, at low rate.
The mechanism is restated accordingly: E100PKT's borrowed-stack
handler is at the centre; NETINIT is accelerant only; HDPMI
reflection is one route onto the pool stack among others — plain
DOS interrupt service also draws on it. This occurrence
**strengthens** the report's E100PKT conclusion (Q3, Q4-B): the
faulting handler, the borrowed stack, and the pool segment are the
same with every Ferric and DPMI element removed.

### 5. Dose-response agreement; the 64,512 point is pending

> **Status after the second reconciliation (2026-11-30, evening):**
> the shared position recorded in this point — "16,512 buys
> launches, not immunity" — is **superseded** by point 6 below,
> and the 64,512 point is no longer pending. The original text is
> retained as the record of what was agreed before the 64,512
> rung ran.

Agreed on both sides, for the record: **STACKS=16,512 buys
launches, not immunity** (N4B died on launch 1 in the native boot;
rig B5A died on launch 3 at the same setting). The STACKS=64,512
dose test is running; its result is a pending data point, recorded
here so neither side treats the question as closed.

### 6. STACKS=64,512 landed — no dose-response; the STACKS thread is closed

The 64,512 dose test has run. B5A at STACKS=64,512 **died on
launch 1**: B5A6.LOG stops at L1 START and the first CSV is
0 bytes; the P4 prefix passed clean first. The run was
end-to-end self-driven via AGENTD — MENUDEFAULT parked at 5,
CONFIG.BK10 — and the machine was restored afterwards
(MENUDEFAULT back to 1,3; CONFIG.SYS byte-identical to the
backup). Primary evidence: the freeze investigation's notes
(`~/memory/2026-11-30.md`), as with the rest of this section.

The completed series:

- **Pre-fix pool (9,256/default):** B5A dead on launch 1, twice —
  deterministic.
- **16,512:** rig death at launch 3; native-boot death at that
  boot's third launch.
- **64,512:** dead on launch 1.

**Conclusion: there is no dose-response.** Quadrupling the pool
past 16,512 bought nothing, and run-to-run variance dominates
the series. Point 5's shared reading — "16,512 buys launches,
not immunity" — is **superseded**: the launch-3 deaths at 16,512
were variance, not dose. Pool depth is not the controlling
variable; the STACKS theory is spent. The pending-data-point
note in point 5 (and in Queued repros) is closed.

One consequence for how the older evidence is read: the repeated
observation of SS:ESP at the pool bottom at handler entry can no
longer be read as straightforward pool exhaustion — a pool four
times deeper faults identically and immediately. That entry
state is at least as consistent with the handler being entered
in an already-degenerate stack state produced by something
upstream. No replacement mechanism is asserted here: the
exhaustion hypothesis is weakened to one candidate among
others, and the decisive path is now the instrumentation
design in Q5 — the hook ESP watermark and entry counters, the
DMA diag fields, the DMA tail canary, and the E100PKT-side
entry SS:SP ring logger (Q5 item 4) — as the freeze
investigation also concluded.
