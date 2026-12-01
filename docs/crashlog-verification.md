# CRASHLOG verification — Jemm hook surface, from primary sources

Verification leg for the CRASHLOG.JLM build (spec: `CRASHLOG-SPEC.md` in the
freeze-investigation evidence pack). Research only: no code was written, and
nothing here was tested on hardware. Every claim below is cited to Jemm's own
source at the version the DynaBook actually runs.

## Sources and version pin

- Jemm source: `Baron-von-Riedesel/Jemm`, **tag v5.87** — the build the
  Ferric platform pins for the DynaBook (recorded in the Gate 1 architecture
  notes, 2026-11-20). All `JEMM32.ASM` / `VMM.ASM` line numbers below are
  from that tag.
- JLOAD is part of the same repo (`Tools/JLOAD/`). This matters: two of the
  mechanisms below live in JLOAD, not in the monitor.
- Local context: the Ferric JLMs' existing DDB/control-proc registrations
  in this tree (`crates/gate1-svc`, `crates/ferric-*`).

## Headline

**The spec's central hook assumption is wrong.** The service-table control
proc is not an exception event hook and never fires on a fault. The real
pre-display hook surface is a different mechanism — JLOAD's per-fault
V86-fault hook chains — and it covers exactly one of the three fault
classes the spec cares about. CRASHLOG is buildable, but only as a
V86-fault recorder, and the spec's §2 wording ("registers for the monitor's
event call-out … when the monitor is about to display an exception") must
be revised before implementation starts.

---

## Q1 — Event coverage of the control-proc call-out

**Verdict: REFUTED.** The control-proc call-out does not fire for any
exception class. A usable hook exists for the V86 class only (below).

### Evidence

- The feature's own release note scopes it: "service table: added control
  proc member to allow Jemm to call out on certain events; **currently
  'device_reboot_notify' is the only call-out**" (`History.txt`, v5.86
  entry, lines 24–25).
- In the monitor, the control-proc pointer has exactly two call sites,
  both in the reboot path, both with the same message:
  `mov eax, DEVICE_REBOOT_NOTIFY / call vmm_service_table.pControlProc`
  (`src/JEMM32.ASM:2692–2693` and `:2751–2752`, inside `_Reboot`). The only
  message constants defined for it are `SYSTEM_EXIT (5)` and
  `DEVICE_REBOOT_NOTIFY (17h)`, "matches Win9x VMM values"
  (`src/JEMM32.INC:238–241`).
- The exception display path contains no call-out of any kind.
  `handle_exception` (`src/JEMM32.ASM:868–1073`) formats the register dump
  from the frame with `sprintfx`, prints it (`PrintString` at :1003–1005),
  and waits for a key. Nothing between fault entry and display invokes a
  control proc, a fault hook, or any JLM code.

### The hook that does exist: JLOAD's V86-fault chains

The same v5.86 release added a second service-table member, `pV86Faults`
— "allows programs to hook into v86 faults; **used by JLOAD**"
(`History.txt:26–27`; field at `src/JEMM32.INC:233`). Mechanics:

- The monitor calls it at exactly one point: when a V86-mode exception has
  survived emulation and is declared unhandled
  (`src/JEMM32.ASM:1319–1321`, label `noexcrtn` in the `V86_Exc0D` /
  `@@V86_EXC_NOT0D0E` junction). Entry conditions: `EAX = fault number`,
  `EBP -> Client_Reg_Struc`.
- JLOAD replaces that pointer with its own dispatcher
  (`Tools/JLOAD/VMM.ASM:195–196`) and exposes a Win9x-style
  `Hook_V86_Fault` service: one hook chain **per fault number** (0–31),
  each a linked list threaded through a next-pointer cell stored just
  before each hook proc (`Tools/JLOAD/VMM.ASM`, `Hook_V86_Fault` /
  `Unhook_V86_Fault`; dispatcher `V86Faults` at :1146–1152 falls through
  to the monitor's original default handler when a chain is empty).

### Coverage by fault class

- **V86-mode faults — covered.** All V86 CPU exceptions that the monitor
  does not emulate or handle internally reach the chain exactly once:
  exceptions with error codes (08, 0A, 0B, 0C, 0D, 0E) enter
  `V86_Exception` directly (`src/JEMM32.ASM:598–604`); exceptions 0–7 are
  given faked error codes since v5.86 and take the same path; non-0D/0E
  unhandled cases land at `@@V86_EXC_NOT0D0E`, unhandled 0D at
  `V86_Exc0D`, both at the chain call. This includes the **exception-0C
  packet-handler class**: the packet driver handler runs as V86-mode code
  under IRQ reflection, and a #SS there is an ordinary V86-mode exception
  0C arriving at this junction. (What the monitor *emulates* — trapped
  I/O, HLT, special-register moves under 0D — never reaches the chain;
  those never display either, so the chain's set is the
  displayed-or-reflected set, plus faults a V86 INT 06 hook later absorbs
  without a display.)
- **Ring-0 (PL0) faults — not covered.** Monitor/JLM faults dispatch
  straight to `handle_exception_r0` (`src/JEMM32.ASM:720–727`), whose path
  to the display contains no hook call. No documented interface observes
  them.
- **Protected-mode (DPMI/PM32) client faults — not covered, and mostly
  not Jemm's.** Jemm has no protected-mode application support; JLOAD's
  PM-fault hook API is two empty stubs with the comment "the 'PM'
  functions are pretty useless, since Jemm has no support for
  protected-mode apps" (`Tools/JLOAD/VMM.ASM`, `Hook_PM_Fault` /
  `Unhook_PM_Fault`). Client faults belong to the DPMI host (HDPMI32i, a
  separate project) first. Whether and when a client fault escalates into
  a JemmEx display is **not determinable from Jemm's source** — the
  evening's evidence shows empirically that at least one did (the
  option-1 exception-06 screen, a client code selector in the frame), so
  the escalation exists, but any path it takes enters `handle_exception`
  *after* the last hook point. A V86-chain recorder will not see it.

### The INT 68h fallback does not cover the gap

**REFUTED as a frame source.** The INT 68h interface is the Win386/Deb386
kernel-debugger API (`src/DEBUGSYS.INC:2–16`: identify = AH=43h returning
AX=0F386h). Jemm probes for it once, at init
(`src/JEMM16.ASM:935–969`), and a positive answer sets `bKD`
(`src/JEMM32.ASM:175`). What `bKD` buys is redirection of Jemm's internal
**log** output (`@dprintf`) — a debug-build facility. In the release
source the character-output redirection block is compiled out entirely
(`src/DEBUG.ASM:30–40`, wrapped in `if 0`), and the exception dump itself
is never routed through it: `handle_exception` prints via its own
`PrintString` path, unconditionally to the display. Emulating a kernel
debugger would therefore receive, at best, one-line debug log strings
from a debug build — never a register frame, and from the stock v5.87
binary the DynaBook runs, nothing at all. The spec's §4.1 fallback should
be dropped.

### What remains for the QEMU/silicon legs

- Confirm empirically that a chain hook for fault 0C fires for a
  reflected-IRQ V86 fault with the expected frame (the source path is
  unambiguous, but the IRQ-reflection entry arrives via the monitor's
  case-3 path and deserves one live proof).
- Settle the PM-client escalation path from the HX/HDPMI side if that
  class must be recorded; from Jemm's side it is unobservable by design.

---

## Q2 — The frame at hook time

**Verdict: PROVEN** (for the V86 class): the hook sees the very structure
the display path reads, with the same values — plus three form notes the
record format must respect.

### Evidence

- One structure serves both. `Client_Reg_Struc`
  (`Include/JLM.INC:282–302`): PUSHAD image (EDI, ESI, EBP, reserved,
  EBX, EDX, ECX, EAX), then `Client_Int` (+32), `Client_Error` (+36),
  `Client_EIP` (+40), `Client_CS` (+44), `Client_EFlags` (+48),
  `Client_ESP` (+52), `Client_SS` (+56), `Client_ES/DS/FS/GS`
  (+60/+64/+68/+72).
- At the chain call, `EBP` points at the live frame on the monitor stack:
  `V86_Exception` builds it (`pushad / mov ebp, esp`,
  `src/JEMM32.ASM:1099–1101`) and it is still the frame pointer at the
  `noexcrtn` junction (`mov eax,[ebp].Client_Reg_Struc.Client_Int`,
  :1320). The display entry for V86 faults, `handle_exception_ebp`
  (:879), consumes the identical pointer and layout; the printed fields
  are read straight out of it by the `exc_str` template
  (`src/JEMM32.ASM:498–527`).
- The chain contract is documented at the dispatcher: "in:
  ebp=client_reg_struc, eax=fault#; the fault handler may either pass the
  fault to the previous handler (all regs preserved then) OR do a RET
  (all GPRs except EBP/ESP may be modified)" (`Tools/JLOAD/VMM.ASM`,
  comment above `V86Faults`, :1138–1145).

### Form notes (where the frame is *not* the screen)

1. **CR0/CR2/CR4 are not in the frame.** The display reads them live from
   the CPU while formatting (`src/JEMM32.ASM:944–962`). A hook that wants
   them — the spec's record does — must read them itself at hook time;
   it runs in ring 0, so it can. Values will match the screen's, since
   nothing between hook and display reloads them.
2. **The screen's "CR2" field is conditional.** The template's CR2 slot
   prints CR4 instead whenever the exception is not 0Eh and CPUID is
   available (`src/JEMM32.ASM:949–959`, the `exc_cr2` label byte is
   rewritten). The spec's format stores CR0, CR2 and CR4 as separate
   fields — strictly more faithful than the screen; the reader's
   "same layout as the screen" goal (§3) should note the divergence.
3. **V86 semantics in the IRET part of the frame.** For V86 faults,
   `Client_CS`/`Client_SS` are segments and `Client_EIP`/`Client_ESP`
   hold IP/SP (16-bit values in the low halves). The display computes the
   [CS:IP] byte dump from linear `CS*16+EIP` (`src/JEMM32.ASM:929–932`)
   and renders **8 bytes**; the spec's 16-byte capture and 192-byte stack
   read must do the same segment arithmetic (`SS*16+ESP`) and clamp
   exactly as the spec's §2.1 already prescribes. Neither the byte dump
   nor any stack bytes exist in the frame — both are reads the recorder
   performs itself, at hook time, from the frame's pointers.
4. **Ring-0 frames are poorer** ("the Client_Reg_Struc may miss all
   fields beyond Client_EFlags", `src/JEMM32.ASM:894–895`; SS/ESP are
   reconstructed by the display code) — moot for the recorder, since no
   hook observes that class (Q1), but it bounds any future PL0 design.

Timing: the chain runs *before* the default handler decides between
simulating INT 06 and displaying (`src/JEMM32.ASM:1321` precedes
`V86_Fault`'s routing, :1330–1345). For every V86 fault that does
display, hook-time frame == display-time frame. The chain also fires for
some faults that never display (absorbed by a V86 INT 06 hook) — a
superset the reader should be prepared for.

---

## Q3 — INT 13h extensions (AH=43h) on the DynaBook BIOS

**Verdict: UNRESOLVED from sources.** Nothing in Jemm, in this repo, or
in the local hardware record settles whether the DynaBook's BIOS offers
EDD extended writes for the internal HDD. This stays a silicon question,
exactly as the spec's §4.3 already leaves it — but the probe is trivial
and should be the first hardware leg, before any recorder code depends
on the answer.

### What the sources do say

- Jemm is disk-agnostic here; it neither uses nor documents INT 13h
  extensions. No evidence either way in the monitor source.
- The local hardware record (`docs/hardware/dynabook-ss2000m-*.txt`,
  the freeze-investigation pack) documents the machine's PCI, CardBus,
  Ethernet and Wi-Fi in depth and says nothing about BIOS disk services.
  The boot profiles do load LBA-aware DOS disk drivers (UHDD, LBACACHE),
  which is suggestive of an LBA-capable setup but proves nothing about
  BIOS EDD: those drivers program the controller directly.

### What the CHS fallback needs to know (spec §2.2, made concrete)

If AH=43h is absent, the load-time (never fault-time) preparation must
additionally:

- read the drive geometry once via INT 13h AH=08h and precompute, for
  every ring slot, a CHS triple alongside its LBA — the fault-time write
  then uses AH=03h with registers prebuilt in the JLM, same
  one-sector discipline;
- verify at arm time that **every** slot's LBA falls inside the
  CHS-addressable region (cylinder ≤ 1023 in the translated geometry);
  a buffer file created beyond that region must refuse to arm, exactly
  as a fragmented file does — this is a new arm-time check the spec
  should name;
- treat geometry as per-drive data captured at arm time, never assumed
  (BIOS translation modes differ; the AH=08h answer under the boot's
  translation mode is the only safe source).

### What remains for the silicon leg

A ~20-line probe: INT 13h AH=41h with BX=55AAh against DL=80h (install
check + capability bitmap), then AH=48h for the drive-parameter block.
Run it in the recovery profile before the QEMU test plan (§5.1) is
finalised, because the QEMU leg's BIOS (SeaBIOS) *does* provide EDD and
cannot stand in for this answer.

---

## Q4 — Chaining and interaction with Ferric's JLMs

**Verdict: PROVEN.** Two separate chains exist; neither interferes with
a recorder, provided the recorder obeys the V86-chain contract — and one
contract rule is load-bearing for the spec's safety section.

### The control-proc chain (relevant only to reboot/exit, per Q1)

- Dispatch lives in JLOAD: `call_control_procs` walks the DDB list and
  calls each `DDB_Control_Proc` with the message in EAX, `pushad`/
  `popad` around every call (`Tools/JLOAD/VMM.ASM:1768–1781`). JLOAD
  installs this dispatcher into the service table's control-proc slot
  when it initialises (`Tools/JLOAD/VMM.ASM:197`).
- Order is **load order**: `VMM_Add_DDB` appends each new DDB at the
  list tail (`Tools/JLOAD/VMM.ASM:1816–1856`), so the first-loaded JLM
  is called first. Every registered JLM is called for every message;
  there is no short-circuit.
- Ferric's current registrations are inert: all six JLM stubs in this
  tree (core `gate1-svc`, VBE, SD, PMU, exFAT, NTFS) declare a
  `DDB_Control_Proc` whose body is `clc / ret` — e.g.
  `crates/gate1-svc/asm/jlm_stub.asm:283–285` (its comment names
  SYSTEM_EXIT / DEVICE_REBOOT_NOTIFY as the intent; the body ignores
  both). A CRASHLOG control proc would be the first Ferric consumer of
  any control message, and load order versus FERRIC.JLM changes nothing
  it can observe, because the only messages are reboot/exit notices.

### The V86-fault chains (the recorder's actual home)

- Per-fault-number lists, newest hook at the head
  (`Tools/JLOAD/VMM.ASM`, `Hook_V86_Fault` inserts at
  `[eax*4+v86faulthooks]`; `Unhook_V86_Fault` unlinks). A hook observes
  its fault when the chain reaches it; hooks registered earlier for the
  same fault run after it.
- **The load-bearing rule:** a hook has exactly two exits — chain to the
  previous handler with all registers preserved, or RET. RET is the
  "handled" signal: control returns to the monitor at
  `src/JEMM32.ASM:1322`, which pops the frame and IRETDs back to V86,
  resuming at the faulting CS:IP. A recorder that RETs without chaining
  would therefore *swallow every fault it records* and re-execute the
  faulting instruction — the opposite of the spec's observation-only
  rule (§2, §6). **The recorder must record, then chain to the previous
  handler, unconditionally.** With that rule, load order versus
  FERRIC.JLM is immaterial: no Ferric JLM hooks any V86 fault today
  (grep of `crates/` for the hook service: no hits), so a recorder
  loaded before or after the core sits alone in its chains either way;
  and if a future Ferric JLM joins a chain, record-then-chain keeps both
  observers whole regardless of order.
- One more ordering fact for the test plan: the chain fires before the
  default handler's display decision (Q2), so the record is written even
  for faults the machine then absorbs — sequence numbers may show
  records with no corresponding screen. That is expected behaviour, not
  corruption.

---

## Constraints extracted for the implementation order and record layout

From the spec, re-read against the findings above:

1. **Hook registration is per fault number.** Implementation order must
   start with the chain-registration surface (which fault numbers to
   hook — minimally 06, 0C, 0D, 0E; the chain API caps at 31) and the
   record-then-chain discipline, before any disk code: a fault swallowed
   by a half-built recorder is the spec's own worst case (§2.3).
2. **The record's register block can be a near-verbatim copy of
   `Client_Reg_Struc`** (76 bytes, layout in Q2) plus the three control
   registers read at hook time. The spec's 84-byte register allocation
   (§2.1) holds: 21 dwords = the frame's 19 dwords + CR0/CR2/CR4 minus
   the frame's reserved dword — the layout should name the frame as its
   source so the reader can diff record against screen mechanically
   (spec §5.1's field-for-field check).
3. **Reserved-field placement for the Ferric instrumentation** (ESP
   watermark, DMA phys/lin pair, tail-canary state): these are
   Ferric-core diag values, *not* monitor frame fields — they belong in
   the spec's reserved region (§2.1), read from the core's diag scratch
   at hook time, and must stay zero when the core is absent so the
   format needs no bump (the spec's stated intent). Nothing in Jemm's
   interfaces constrains their offsets; the only constraint is the
   spec's own: consumers that ignore the reserved region must parse a
   v1 record unchanged, so instrumentation fields may only ever occupy
   bytes the v1 layout already reserves.
4. **Arm-time work grows by the Q3 items** (geometry capture + per-slot
   CHS table + CHS-reach refusal) if the silicon probe refuses EDD;
   the fault-time path is unchanged either way — one sector, prebuilt
   packet/registers, at most one retry (§2.3).

## Spec assumptions the evidence contradicts

1. **§2 / §4.1: the control-proc call-out as the exception hook.**
   Refuted (Q1). The buildable hook is JLOAD's V86-fault chain; the
   design's centre of gravity moves from "the monitor calls us before
   displaying" to "we sit in the V86 unhandled-fault chain and record
   before the default handler routes".
2. **§4.1 fallback: INT 68h debugger emulation.** Refuted as a frame
   source (Q1); it yields debug log strings from debug builds only.
3. **§1 / §4.1 coverage expectation.** "Every monitor-displayed
   exception" is not recordable from any single hook: PL0 faults and
   DPMI-client faults have no hook surface in Jemm v5.87. The two crash
   classes that motivated the spec split across this line — the
   exception-0C packet-handler class is V86 and recordable; the
   exception-06 class observed in a DPMI client is, from Jemm's side,
   not. The spec's test plan (§5.3, "either class") should be re-scoped
   to promise the V86 class and treat the PM class as best-effort-nil
   until an HX-side answer exists.
