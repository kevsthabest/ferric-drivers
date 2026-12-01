# VBE.JLM — Full-Service Driver Plan

Status: drafted 2026-11-30, on branch `integration/vbe-benchmark`.
Base: main `46572be` (post PR #3) + PR #4 (`feat/vbe-benchmark`) merged
cleanly, zero conflicts. Main is untouched by this plan's work until
each phase passes its gate.

This plan covers two things:

1. Resolving every concern from the 2026-11-30 review of the VBE
   drivers on main.
2. Growing VBE.JLM from a 2D-acceleration helper into a full-service
   DOS display driver: the complete layerable VBE surface, the full
   proven BladeXP acceleration set, and the consumer contract the
   ferric-gui-sdk already programs against.

---

## Where the driver stands today

Shipped on main (ABI v1.0, ops 0–6): Ping, GetCaps, SetLfb (registers
a mode the BIOS already set), FillRect, BitBlt (screen-to-screen),
Sync, ReleaseHw. Software LFB engine for any probed mode; Trident
CyberBlade XP-Ai1 (1023:8820) hardware engine for fill/copy with
automatic software fallback.

Already built but unmerged (PR #4, now on the integration branch):
negotiated Upload (op 7, cap bit 7, 16-byte header + ≤4096 B inline
pixels), a VRAM offscreen arena with generation-safe handles,
pitch-matched cached-surface hardware blits, an opt-in Trident
hardware cursor session, RGB555 software support, packed-fill and
blit reworks in the software engine. The branch's own checkpoint
commits classify this as prototype coverage, not hardware
qualification.

The real consumer is already ahead of main: ferric-gui-sdk (main
`e2280a9`) mirrors op 7 / cap bit 7 and negotiates upload at runtime.
Against drivers main the negotiation silently disables and the SDK
falls back to CPU upload.

## Qualification evidence so far (integration branch, 2026-11-30)

- Merge of PR #4 onto current main: clean, zero conflicts.
- Host tests on the merged tree: **31/31 pass** (abi 11, ferric-vbe
  20). Baseline on main: 19 (abi 10, ferric-vbe 9). +12 tests, none
  lost. (Run in a stripped-config harness copy — see Phase 0, item 5:
  the repo as shipped cannot run its own host tests.)
- i386 JLM target build of the merged tree: clean
  (`cargo build --release -p ferric-vbe`).
- Focused review of the new modules: the live upload path is tight
  (validation order, LFB-overlap rejection, sync-before-write all
  verified); arena handle/serial design is sound; cursor
  save/restore covers every register the session writes. Open items
  are listed as Phase 1/3 work below.
- Not yet done: full JLM link build (LAZYDOG Docker gate), QEMU
  smoke, DynaBook hardware qualification of upload/arena/cursor.
  Per this repo's AGENTS.md, hardware qualification runs through
  the private dynabook-agentd coordinator: build and validate here
  first, pin the source commit + CI run + artifact hashes, and
  submit a reviewed fixed test adapter and manifest — no ad-hoc
  hardware runs, and no physical pass is reported without the
  collected evidence meeting the test's criteria.

---

## Phase 0 — Fix the review findings (integration branch, before any landing)

**Status: DONE 2026-11-30 (`0c25568`).** All items below landed
with their proving tests; host suite 37/37, i386 target build
clean, all cbprobe clients assemble. Not yet proven: the full
JLM link build (LAZYDOG Docker gate — Phase 1 step 1) and any
hardware behaviour (Phase 1 coordinator run).

Each item names the finding, the fix, and the test that proves it.

1. **GE stride wrap (FAIL).** `trident_2d.rs` `compute_mode_params`
   does `pitch_px.wrapping_shl(shift)` with no range check; an
   ABI-valid 4096-wide 32bpp mode programs stride 0 and the GE
   corrupts VRAM while reporting success. Still present on the
   integration branch.
   Fix: checked encoding — reject `pitch_px` values that don't fit
   the offset field for the depth's shift, returning
   `VBE_ERR_INVALID_MODE` so SetLfb degrades to the software engine
   (the existing swallow path). Test: host test with 4096×1024×32bpp
   and an oversized-pitch 16bpp mode asserting `INVALID_MODE` and
   `hw_ready == false`; existing register-sequence tests unchanged.
2. **Caps/state truthfulness.** `build_caps` must consult `hw_fault`
   (no HW backend advertised after a latched fault), `wait_idle`
   timeout must clear `hw_ready`, and SetLfb must not commit
   `st.mode` until configure succeeds — on a faulting configure,
   caps must keep reporting the previous (or no) mode.
   Tests: mock-bus timeout during configure and during sync, then
   GetCaps assertions.
3. **Lifecycle leaks.** DllMain detach must call the release path:
   sync + disable MMIO, unmap the LFB, and unmap the BAR1 MMIO
   reservation (today no code path ever unmaps `mmio_lin`).
   `reset()` must unmap before zeroing. Test: host-level init →
   set → release → detach sequence asserting both unmaps happen
   (map/unmap stubs count calls under `cfg(test)`).
4. **ABI wart cluster.** Unknown opcode returns
   `VBE_ERR_UNSUPPORTED` (6) instead of the undefined `0xFFFF`, in
   both dispatchers. PM32 Ping writes full dwords to CLIENT_EAX/EBX
   like every other PM op. PCI probe: either check the revision
   against the verified 0x82 or document explicitly that any 8820
   revision is accepted and why. The colour-shift fields are dead
   (nothing reads them): either wire them into the software fill
   path or mark them reserved/informational in the ABI doc.
5. **Build/test infrastructure.** (a) Make the host suite runnable
   as shipped: the workspace `.cargo/config` forces the i386
   build-std onto host targets, so `cargo test` fails out of the
   box; add a documented host-test entry point (script or config
   split) and record the command in BUILDING.md. (b) Run the
   386-purity check on the final linked VBE.DLL as well as the
   intermediate object. (c) build.sh writes out/VBE.JLM only after
   all guardrails pass (build to a temp name, rename on success),
   so a failed or stale artifact can't masquerade as current.
   (d) Add an INT 21h scan to the read-only checker set, matching
   the stub header's claim, and run the asm-purity check over the
   cbprobe clients.
6. **Qualification clients tell the truth.** VBEDIAG compares
   `abi_version` against `FERRIC_VBE_ABI_VERSION` and fails on
   mismatch. VBECTL's 2D path Pings first, validates GetCaps
   contents (version, backend byte ∈ {0,1,2}), and prints
   `VBE_ACCEL_NONE` as NONE, not SW_2D.
7. **Arena configure atomicity** (from the integration-branch
   review): `VramArena::configure` invalidates the live arena
   before validating the new parameters, so a rejected reconfigure
   destroys existing surfaces. Validate first, invalidate only on
   success. Test: configure → allocate → failed reconfigure →
   original handle still resolves.

Gate to leave Phase 0: host suite green including the new tests,
i386 build clean, review pass on the diff.

## Phase 1 — Land the negotiated Upload (op 7)

The SDK contract already exists (gui-sdk `docs/NEGOTIATED-VBE-UPLOAD.md`):
ABI 1.0 unchanged, cap bit 7 opts in, header + inline payload via
the guarded conventional-memory transport.

Work: full JLM link build in the LAZYDOG Docker gate (386 purity,
asm purity, read-only checks on the final artifact); QEMU smoke
extending `qemu_vbebench_smoke.py` to load VBE.JLM and exercise op 7
against the software engine; DynaBook qualification through the
dynabook-agentd coordinator (pinned artifacts, fixed adapter) —
VBEBENCH visible-upload diagnostic, pixel readback proving
neighbour pixels untouched, SDK `DILLO_FERRIC_UPLOAD=1` run with
MMX/SSE upload disabled, measuring negotiated vs direct LFB upload
at the same mode/content (the SDK doc is explicit: no speedup is
claimed in advance; correctness first, numbers second).
Also: document in the ABI that `payload_bytes` is trusted — the
driver bounds it to conventional memory but cannot verify the
caller's real buffer length (integration-branch review, item 4).

Gate: silicon pixel-proof + SDK end-to-end run; then the
integration branch is a merge candidate for main (Phase 6 decides
the landing order with Phases 2–3).

Progress 2026-11-30: step 1 done — the full link build ran in
the LAZYDOG Docker gate at 7c74f0e (VBE.JLM 18,432 B, sha256
ca9f7a3c…; all guardrails green; cbprobe clean). One blast-radius
fix followed: the Phase 0 INT21_DOS checker rule broke
gate1-svc's build, whose real-mode .COM stubs use INT 21h
legitimately — the rule is now opt-in (--forbid-int21, passed by
ferric-vbe's build only). Step 2 done: the existing smoke's /U
runs are CPU uploads, not op 7, and VBEBENCH /G is Trident-gated
in bench_preflight (it requires the 0x88201023 PCI ID in caps),
so a dedicated client, VBEUPTST, now exercises op 7 against the
software engine — qemu_vbeupload_smoke.py JLOADs the pinned
VBE.JLM in the parent project's PXE image (VBE.JLM replaced with
the artifact under test) and requires upload_verified=1 with
zero mismatches, including the truncated-payload rejection case.
PASS at the pinned build. The pre-existing vbebench smoke still
passes unchanged. Step 3 done — silicon pixel-proof: the pinned
package was staged at C:\VBE1\ on the DynaBook via AGENTD (all
hashes verified on-machine) and run in the Connected profile:
VBEDIAG abi=00010000 with the Trident 8820 detected,
VBEUPTST upload_verified=1 mismatches=0 errors=0 at 800x600x16,
VBEBENCH GPU upload_verified=1 copy_verified=1 overlap_cases=6
mismatches=0 at 800x600x32 (RESULT.TXT sha256 9e0af2bd…).
Step 4 done — SDK end-to-end on silicon: production DILLO14.EXE
(dillo-dos main a5e961a, SDK pin 8bd7f48, sha256 fa9e7baf…)
ran the scripted scroll workload over a fixed local page on the
DynaBook with the pinned VBE.JLM, two sessions per config,
MMX/SSE upload off throughout (VU.LOG sha256 7be95da8…). Direct
sessions: negotiated path correctly idle (bytes=0 calls=0).
Negotiated sessions: Ferric upload bytes=3909228 calls=1261 and
bytes=3067008 calls=986 through op 7, all four sessions ending
in normal exit with failures=0, scroll rejected=0, MCB clean.
Present totals overlap between configs at this sample size —
an end-to-end functionality proof and a rough cost band, not a
tight perf qualification; consistent with the SDK doc, no
speedup is claimed for the negotiated route. **Phase 1 is
complete: the upload op is gate-built, QEMU-proven,
silicon-proven at the driver level, and exercised end-to-end
by the real consumer.** The integration branch is a merge
candidate for main under the Phase 6 landing order; merging
awaits the maintainer's call, and PR #4 stays open meanwhile.

## Phase 2 — Offscreen surfaces and cached blits (wire the arena)

The arena and `blit_cached` exist but no opcode reaches them.
Add ops: CreateSurface / DestroySurface / BlitSurface (working
names), ABI v1.1 (minor bump; v1.0 clients unaffected — the
version-compat rule already accepts newer minor). Handles cross
the ABI as (slot, serial) pairs; the arena's generation checks do
the stale-handle rejection. Offscreen region comes from the
firmware-reported offscreen offset/length the branch already
captures; the driver must refuse regions it cannot verify against
the mapped LFB size.
Qualification: SDK offscreen path (its compositor currently peaks
at 0 bytes of offscreen use in Dillo browsing — the tenant is the
FLTK image-surface backing, so qualify with the FLTK14 harness,
not Dillo), pixel readback per cached blit, stale-handle fuzz in
host tests.
Note the Dillo compositor roadmap item 6 lesson: do not build
consumers for surfaces nothing allocates. This phase lands the
driver capability + harness proof; SDK adoption is the SDK's own
roadmap item.

Progress 2026-11-30: the combined Phase 2+3 gate build ran in
the LAZYDOG Docker gate (branch feat/vbe-phase2-3 at 21a225e;
bundle sha256 266421b6541bd7e04e755a83ccc3eb5873b8f3e13d0cacda173cf69a031574bf;
image ferric-dos-build:gate1 sha256 3cf83690…; runner exit=0).
All guardrails green: 386 purity on the intermediate and
converted objects (3,859 instructions each), asm purity,
read-only/INT21 guardrail on sources and the final binary,
temp-then-rename publish. The gate-built VBE.JLM (ABI
0x0001_0002, surfaces + cursor ops) is 26,624 B, sha256
0418491c68f6ee4aa5bfd9a6caa1fda0893487b546eeb45ca84c934a15d9ebee,
pinned in out/ as VBE-V12.JLM. VBESURF (12,912 B, sha256
4b9e00b1…) then proved the dispatched path end-to-end in QEMU
against that JLM — 12/12 assertions: the firmware-verbatim
ConfigureArena is refused fail-closed (rc=3 INVALID_MODE), the
derived region configures (rc=0), cap bit 8 is advertised,
create/upload/blit/destroy/release all return 0, the blit
readback is pixel-exact with the sentinel border untouched
(mismatches=0), and both a forged handle and the destroyed
handle are refused with STALE_HANDLE (9). The regression
clients needed one diagnostic note: pinned VBEUPTST and
VBESCRL2 hard-require ABI exactly 0x00010000
(`cmp dword [caps_buf], 0x00010000 / jne`) and refuse the
v1.2 JLM at that gate — by design, as they are pinned
Phase 1 / OPER-fix evidence tools. With throwaway copies
whose only change is relaxing that compare to any 1.x (the
VBEDIAG rule; diagnostic-only, never committed, pins restored
and hash-verified afterwards), both suites pass against the
v1.2 JLM: op 7 upload_verified=1 mismatches=0 errors=0, and
VBESCRL2 all 6 cases mismatches=0 failures=0, so no v1.0-op
regression hides behind the version gate. Still outstanding
for this phase: the FLTK14 harness qualification on silicon.

## Phase 3 — Hardware cursor (qualify, then enable)

The cursor session code is complete but self-describes as "not
enabled or advertised yet". Two hardware unknowns from review
must be resolved on silicon or against X.Org `trident_dac.c`
before any enable:
1. Cursor colour registers: `set_colors` writes 4 bytes per colour
   into CRTC 0x48–0x4B / 0x4C–0x4F; if the layout is 3-byte RGB,
   the 4th byte lands on an unestablished register.
2. `MmioCursorRegs` reads back the CRTC index through the BAR1
   MMIO mirror (0x03D4); on classic VGA that port is write-only.
   Verify the mirror returns the live index on the 8820.
Then: acquire/release pixel-and-register audit on the DynaBook
(save range 0x40–0x50 restored byte-identical, control register
restored last), cursor over accelerated content, and only then
advertise a cursor cap bit. The resident core's INT 33h graphics
mouse (Stage G gfx-mouse) is the integration consumer.

Silicon verdicts (2026-11-30, VBECURP probe on the DynaBook,
four identical runs, failures=0; log VCURP.LOG sha256
c9401636767eb6773edea10dd9eeca0952027f0b96ffbff2a1bbd86257091b53;
chip rev 0x82):

1. Colour layout — RESOLVED: three stored bytes per colour.
   Written patterns read back exactly in the low three bytes of
   each colour group through legacy ports (`colorA legacy
   fg=11223300 bg=55667700`); the 4th byte (CRTC 0x4B / 0x4F)
   stores nothing and reads 00, and the alias test (`alias
   fg1=A1 fg4=00`) shows no 3-byte ring — a slot-4 write leaves
   slot 1 untouched. The colour model is 24-bit, and a 4th-byte
   write is a harmless no-op. Consequence: `set_colors` writes
   three bytes per colour.
2. MMIO mirror — RESOLVED: broken on the 8820 for CRTC access.
   Index reads through the BAR1 mirror return FF on every index
   probed (00/10/40/48/50), data reads return FFFFFFFF, and data
   written through the mirror reads back garbled through legacy
   ports (`mmio-written legacy-read fg=20000000 bg=A0000000`).
   Only index writes land (MMIO-write → legacy-read returns the
   index). Legacy-port access is consistent in both directions.
   Consequence: cursor CRTC access must use legacy ports
   0x3D4/0x3D5; `MmioCursorRegs`, which read the index back
   through the mirror before every access, is replaced by a
   legacy-port implementation that never reads the index back.

Still outstanding before a cursor cap bit is advertised: the
acquire/release audit above with the real session wired to the
legacy-port regs, and cursor over accelerated content.

Implementation (2026-11-30, host-side on feat/vbe-phase2-3; the
cap bit is implemented and host-tested but NOT silicon-qualified
— the outstanding items above still gate any hardware claim):

ABI v1.2 (0x0001_0002) adds the cursor ops. SHOW and HIDE are
separate ops rather than flags on MOVE, so a client never has to
track visibility state the driver already owns (Decision,
2026-11-30):

| Op | Name | Request |
|----|------|---------|
| 0x0D | CURSOR_ACQUIRE | VbeCursorAcquireReq (fg, bg) + 1024-byte image inline |
| 0x0E | CURSOR_SET_IMAGE | VbeCursorSetImageReq + 1024-byte image inline |
| 0x0F | CURSOR_SET_COLORS | VbeCursorColorsReq (fg, bg) |
| 0x10 | CURSOR_MOVE | VbeCursorMoveReq (i32 x, i32 y) |
| 0x11 | CURSOR_SHOW | — |
| 0x12 | CURSOR_HIDE | — |
| 0x13 | CURSOR_RELEASE | — |

- Colours are 0x00RRGGBB; the top byte is documented as not
  stored, per verdict 1 above. MOVE takes the post-hotspot
  top-left and honours the session contract (fully offscreen
  hides; partially negative uses the hardware offset registers).
  ACQUIRE starts hidden and answers BUSY when a firmware cursor
  is visible or a session is already held. No new error codes:
  NOT_CONFIGURED / BUSY / INVALID_RECT / UNSUPPORTED carry the
  whole surface, and RELEASE stays available while a hardware
  fault is latched because it is the recovery path.
- Cap rule: `VBE_CAP_HW_CURSOR` (1<<9) is set only when a Trident
  is probed AND a mode is active AND the arena is configured AND
  the cursor reservation is held at the flip-page pool's tail AND
  no fault is latched — the same configuration-state style as the
  Phase 2 surfaces bit.
- Reservation model: the cursor image lives in a driver-owned
  region at the tail of the flip-page pool — 1024 bytes,
  1024-aligned, ending at the lower of the pool's end and
  CURSOR_LIMIT (4 MiB − 4096), reserved by ConfigureArena before
  any client surface exists, freed only at arena teardown. The
  Phase 2 arena itself cannot source it: ConfigureArena
  validates the arena start against the whole reserved
  image-page set, so for a mode whose pages fill the aperture
  the arena begins above CURSOR_LIMIT and holds no space under
  it (amendment record at the end of this phase). Client
  surfaces can therefore never starve ACQUIRE (host test: all
  16 slots filled and the arena fragmented, acquire still
  succeeds). Protection is by non-disclosure (Decision,
  2026-11-30): the region's offset never crosses the ABI and
  there is no arena owner flag in this version, consistent with
  the Phase 2 no-owner-token ruling.
- Lifecycle: SetLfb, ReleaseHw and detach tear the session down
  exactly as they invalidate surfaces — registers restored,
  control register last, BEFORE the arena invalidation releases
  the reservation. A re-ConfigureArena follows the same
  discipline: validation first (a failed configure changes
  nothing, session included), then the session's registers are
  restored, then the arena is invalidated and the reservation
  re-placed under the new geometry.
- Wiring: the session runs over `LegacyCursorRegs` on the legacy
  CRTC ports; the MMIO path stays deleted. Host coverage is
  dispatch-level against the silicon-model register file (full
  lifecycle, cap gating, BUSY cases, starvation, teardown
  ordering); suite at this commit: abi 14, ferric-vbe 52.
- CRTC 0x39 hazard, confirmed on silicon and fixed:
  VBECURP2's report-only RMW simulation (VCURP2.LOG, sha256
  e56a4bd3…) showed 0x39 holding 0x04 through the legacy ports
  while the MMIO mirror read FF, so `release_hw`'s mirrored
  read-modify-write would have written back 0xFE instead of
  clearing bit 0 from 0x04 — silently destroying the register's
  other bits on every release. The audit found 0x39 was the
  only mirrored CRTC read-modify-write in the driver (0x38 and
  0x3A are never accessed through the mirror; the constants
  remain only as the record of where the mirror sits).
  `release_hw` now performs the clear through the legacy ports,
  mirroring the cursor register layer — index written, never
  read — with a silicon-model host test proving the other bits
  survive (0x05 in, 0x04 out, no MMIO CRTC traffic). Host-side
  on feat/vbe-phase2-3; rides the next gate build.

Gate build (2026-11-30, the combined stage recorded in
Phase 2 above): the v1.2 JLM carrying these ops is gate-built
and pinned (out/VBE-V12.JLM, 26,624 B, sha256 0418491c…).
VBECURP2 gate-built at 7,696 B, sha256
c8aada06b8dc1cb521b6c4dc459d54c2aa92daf84be3ff015c1ff442188f39aa
— byte-identical to the sandbox build, so either copy can
ride the silicon package. The VBECURP and VBECURP2 QEMU
smokes pass 5/5 each against the gate-built JLM
(degrade-clean; QEMU has no Trident). Silicon qualification
of the cursor itself — the acquire/release audit and cursor
over accelerated content — is still outstanding and still
gates any hardware claim for cap bit 9.

VBECURQ2 (2026-11-30, host-side on feat/vbe-phase2-3): the VQ
silicon run showed VBECURQ's top-derived arena (offset
16,363,520) accepted with the cursor cap bit clear — the
region holds no space below CURSOR_LIMIT for the driver-owned
reservation, so the sequence never ran and the degrade path
answered exactly as designed. Whether a LOW arena offset is
accepted is the open question: ConfigureArena validates the
offset against the driver's scanout_end, whose value on the
real Trident BIOS is unknown (the top offset's acceptance
only bounds it at 16,363,520). VBECURQ2
(crates/cbprobe/asm/vbecurq2.asm; VBECURQ itself untouched)
walks a ladder of ConfigureArena offsets — 1, 2, 3, then 4
mode pages of 960,000 bytes, each spanning to the end of the
aperture, the firmware image-page count carried unchanged —
printing every attempt with the cap bits whenever the
configure is accepted, and stops at the first configuration
advertising the cursor bit to run VBECURQ's full sequence
unchanged. If no rung offers the bit, it re-attempts the
original top-derived configuration (413,696 bytes anchored
at the aperture end) as a control and runs VBECURQ's probe
acquire there, so a negative result is checked against the
recorded VQ baseline instead of standing as a client bug
suspect; a control refusal, which would contradict that
record, counts as a failure. What each silicon outcome
proves:

- A rung accepted with cursor_cap=1, sequence clean: the
  client-configuration path to cursor qualification exists,
  and the winning offset measures the real scanout_end from
  above (the first refused rung bounds it from below).
- Rungs accepted but the bit clear at every one: scanout_end
  is not the blocker — the reservation's placement rule is,
  and the ladder log shows exactly which configurations were
  in force when the bit stayed clear.
- Ladder fully refused, control reproducing the VQ result:
  the driver's scanout reservation consumes the low aperture
  and no client-side configuration can place the cursor
  reservation. The cursor then needs a driver-side design
  amendment (a reservation placed outside the client arena,
  or a scanout_end that reflects the mode's real pages) —
  a decision for the user, not part of this client.

Built client: VBECURQ2.COM 10,064 B, sha256
6840f95a0e17d7de08ae6074550b9aeaa9b3856daf89ca1df093bb3c50b6dc16
(sandbox NASM build; the same build reproduces VBECURQ.COM's
established pin byte-identically). QEMU smoke
(qemu_vbecurq2_smoke.py) passes 15/15 against the pinned
VBE-V12.JLM on the degrade path: under SeaBIOS all four rungs
are refused (rc=3) and the control reproduces VBECURQ's QEMU
result (cfg_rc=0, surfaces_cap=1, cursor_cap=0, probe refused
UNSUPPORTED, failures=0) — structure proof only; the ladder's
silicon verdict is still outstanding. The silicon runner
follows the RUNVQ idiom (RUNVQ2.BAT, uncommitted package
material in out/): the client runs with output redirected to
VCURQ2.LOG.

Cursor reservation amendment (2026-11-30, Decision): the
VBECURQ2 silicon run returned the ladder's strongest negative
outcome — ConfigureArena refused (rc=3) at offsets of 1, 2, 3
and 4 mode pages for mode 0x0114, and the control reproduced
the VQ baseline exactly (VCURQ2.LOG, sha256 a78a17e0…). The
scanout reservation (reserve through the last flip page,
Phase 2 ruling 6) closes the low aperture, so an
arena-sourced cursor reservation can never land below
CURSOR_LIMIT for this mode: the two ruled design points
collide, and no client configuration can satisfy both. The
reservation's source therefore moves from the client arena
to the tail of the flip-page pool:
[ min(scanout_end, CURSOR_LIMIT) − 1024,
min(scanout_end, CURSOR_LIMIT) ), computed at ConfigureArena
time from the scanout_end the driver already derives. The
ruled intent is preserved in full — driver-owned, reserved
at ConfigureArena time, never disclosed across the ABI,
starvation-proof — and the region cannot overlap the arena,
whose start is at or after scanout_end by construction. A
pool too small to hold the whole region under the limit
fails closed exactly as before: no reservation, cap bit 9
clear, NOT_CONFIGURED on acquire. Lifecycle is unchanged:
the reservation is held from ConfigureArena until arena
teardown, SetLfb, ReleaseHw or detach, and a live session's
interaction with re-ConfigureArena follows the discipline
recorded in the lifecycle bullet above (validate, restore,
invalidate, re-place; a failed configure changes nothing).
The pool tail is safe to hold because no operation in this
driver can display it; Phase 4 inherits the obligation
recorded there. No ABI change: still v1.2, cap bit 9
unchanged in position and meaning. Host-side on
feat/vbe-phase2-3 (suite: abi 14, ferric-vbe 53); the silicon
re-run is still outstanding. Neither client needs changes:
under the new rule VBECURQ's original top-anchored arena
configuration should light cap bit 9, because the
reservation no longer depends on where the client placed
the arena — the pool tail is below CURSOR_LIMIT regardless.

Gate build (2026-11-30): feat/vbe-phase2-3 at ffdeaa4 —
the cursor reservation amendment above plus the CRTC 0x39
legacy-port fix — built on LAZYDOG in
C:\Users\kevst\luna-gates\vbe-p23-amend (image
ferric-dos-build:gate1, sha256 3cf83690…). Both legs exit
0; guardrails green (386 purity, 3803 instructions; asm
purity across the ferric-vbe and cbprobe sources; the
read-only guardrail on sources and the built JLM). The
amended v1.2 JLM is pinned as out/VBE-V12B.JLM (26,624 B,
sha256
acdd612f0a29b08b794b1620d7f3bf33296f028253aff1792631e1316d1d23f4);
the previous build's pin (out/VBE-V12.JLM, 0418491c…) is
kept untouched as its own evidence. Gate-built VBECURQ,
VBESURF and VBECURQ2 are byte-identical to the sandbox pins
(e6492dbd…, 4b9e00b1…, 6840f95a…), so either copy can ride
the silicon package. Host suite at this commit: 68 green
(abi 14, ferric-vbe 54). QEMU smokes against VBE-V12B.JLM:
VBESURF 12/12; VBECURQ 11/11 and VBECURQ2 15/15 on their
degrade paths (QEMU has no Trident, so the cursor bit
stays clear and the sequences stay skipped, exactly as
designed); the relaxed-gate VBEUPTST and VBESCRL2
regressions both pass, so ops 7 and the OPER-ordering fix
are unregressed under the amended driver. LAZYDOG C: free
30,421,495,808 B before the stage, 30,324,903,936 B after.
The silicon cursor re-run — VBECURQ's original package
against VBE-V12B.JLM, where cap bit 9 should now light —
is still outstanding and still gates any hardware claim
for the cursor.

## Phase 4 — The layerable VBE core surface

Per the VBE 3.0 spec (VESA Core Functions Standard, 1998): the
compliance floor is functions 4F00–4F0A; mode tables and mode-set
programming are inherently BIOS-bound (they live in the ROM), and
this driver deliberately keeps delegating them. What a
register-aware JLM *can* honestly add, cheapest first:

1. **4F07 Set/Get Display Start** — CRTC start-address registers.
   Unlocks page flipping / double buffering and hardware panning;
   includes the BL=80h retrace-synced variant and, where the CRTC
   latches it, the 3.0 scheduled-flip subfunctions (02/82).
   This is the single highest-value missing VBE function for
   games and for the SDK compositor.
   Obligation inherited from the Phase 3 cursor amendment
   (2026-11-30, Decision): while the driver holds the cursor
   reservation at the flip-page pool's tail, SetDisplayStart
   must refuse any display start that would expose the page
   containing the reservation — the reserved page is excluded
   from flip targets for as long as the reservation is held.
   The reservation is safe today only because no operation
   can display that page; this item is what changes that, so
   the refusal is part of its definition of done, not a
   follow-up.
2. **4F06 Set/Get Logical Scan Line Length** — CRTC offset
   register; the prerequisite for virtual-screen panning with
   4F07. Pairs with the driver's existing pitch handling; the
   stride-wrap fix (Phase 0.1) is a precondition.
3. **4F08/4F09 DAC palette format + palette data** — standard VGA
   DAC port sequences; needed by any 8bpp consumer and by
   palette-fade effects. 4F09 is optional on VGA-compatible
   controllers per the spec, but a full-service driver offers it.
4. **4F05 Display Window Control** — in LFB mode the spec
   *requires* it to fail (AH=03h); implement the correct failure
   now. Ruled 2026-11-30: LFB-only — banked-window support only
   if a banked-mode consumer appears.
5. **4F03 Return Current Mode** — bookkeeping, truthful only for
   modes set through paths the driver sees; implement as
   SetLfb-registered mode reporting, documented as such.
6. **4F0A-style protected-mode interface** — the driver already is
   a PM32 provider through its Jemm DDB entry; repackaging the
   hot functions (window, display start, palette) into the
   standard table format lets generic clients use them. Lower
   priority than 1–3; do after the functions themselves exist.
7. **4F10 VBE/PM (DPMS)** — sync-blanking states; layerable,
   small, and genuinely useful on the DynaBook's LCD. Optional
   stretch item.

Explicitly out of scope, with reasons recorded so they aren't
re-litigated: 4F02 mode-set programming and 4F00/4F01 table
synthesis (BIOS-bound; UniVBE-style reimplementation is a
separate project), 4F0B pixel clock / refresh-rate control (PLL
internals), 4F15 DDC/EDID (I²C transport, no consumer), stereo /
dual display start (no hardware evidence or consumer on this
chip), VBE/AI (not a display function).

API shape (ruled 2026-11-30): expose these as new VBE.JLM
ops in the existing ABI (consistent with ops 0–7) *and* document
the mapping to their 4Fxx analogues; do not attempt to hook
INT 10h itself from the JLM.

### Phase 4 status (2026-11-30): designed, ruled, implemented host-side

Design: `docs/phase4-vbe-core-ops.md` (branch
`docs/phase4-vbe-core-ops`). The eight design questions were
ruled on 2026-11-30 (Decision: use the recommendations):

1. One ABI bump for the phase: v1.3 (`0x0001_0003`).
2. Per-family cap bits 1<<10 (display start), 1<<11 (scanline),
   1<<12 (DAC format), 1<<13 (palette), 1<<14 (power);
   WindowControl and GetCurrentMode get no cap bit.
3. SetDisplayStart takes a byte offset only (no (x,y) form).
4. SetScanlineLength adopts the pitch as `mode.pitch` with
   SetLfb-grade invalidation.
5. Scheduled flip ships only after silicon proof: v1.3
   implements the immediate form; `VBE_DS_SCHEDULED` is
   reserved-must-be-zero.
6. Palette is set-only in v1.3: GetPaletteData is allocated
   (op 0x1B) but returns UNSUPPORTED for the whole v1.3 minor.
7. 4F0A: no analogue (the JLM's PM32 DDB dispatch already is
   the protected-mode interface).
8. WindowControl (op 0x1C) returns `VBE_ERR_INVALID_MODE`
   deliberately in LFB mode.

Implementation: branch `feat/vbe-core-ops` (off
`feat/vbe-phase2-3`), commits `9a08b33` (ABI v1.3 contract),
`aa3c0c5` (register layer), `003f651` (provider + dispatchers),
`e786d1b` (VBECORQ). Ops 0x14–0x1F are wired through both asm
dispatchers (V86 + PM32) and the build.sh root set. Register
access goes through `core_regs::LegacyCoreRegs`, the
LegacyCursorRegs pattern generalised (index select before every
access, index port never read); encodings are taken from
xf86-video-trident and Linux tridentfb (display start in 4-byte
units across CRTC 0x0C/0x0D/0x1E/0x27; scanline offset pitch/8
across 0x13/0x29; the DPMS sequence via SR 0x0E unlock, PM port
0x83C8/0x83C6, GR 0x23). Host tests: 81 green (abi 15 +
ferric-vbe 66; baseline was 66), including dispatch-level
coverage per op, scanline adoption tearing down surfaces and a
held cursor session, and the fault-latch answers. i386
`cargo check` clean for abi + ferric-vbe; asm purity and
readonly/INT21 guardrails pass.

Deviations from the design draft, flagged rather than silent:

- **Scanline page-fit check (added).** Beyond the design's
  stated validation, adoption also requires
  `actual_pitch × height ≤ mode.lfb_size`, else UNSUPPORTED:
  every drawing op addresses through `mode.pitch` into a buffer
  that long, so an adopted pitch whose page overruns the
  aperture would leave the provider in a state its own ops
  cannot serve.
- **Power supported-mask is proof-derived.** GetPowerState
  reports mask 0 in v1.3 and SetPowerState refuses every
  non-ON state, per the design's "an unproven state is an
  unsupported state" — the route's encoding table (mask 0x07)
  appears only once the VBEPM leg passes, so that leg's
  qualification build flips `POWER_ROUTE_PROVEN` (the host
  round-trip test already exercises the proven path against
  the model).
- **DAC selection clamps at the floor.** A desired width below
  the 6-bit reset width selects 6 with OK and a truthful
  write-back (the spec's next-lower rule has no lower width to
  select); desired 0 remains INVALID_RECT.
- **GetPaletteData refuses in every state.** The v1.3 refusal
  is unconditional (after the fault check) rather than gated
  on an active mode: the op is unimplemented, not
  unconfigured, in this minor.

Silicon gates remaining — no silicon claim is made for any
Phase 4 op, and all five cap bits stay clear behind per-family
route-proof flags in `build_caps`:

- **Access-route proof (shared, blocking).** Legacy-port CRTC
  access is proven only in BIOS state (VBECURP); Phase 4 ops
  run in the live state with the graphics engine enabled,
  where the Phase 3 work notes VGA PIO may be blocked. The
  evidence rides the pending Phase 3 silicon package
  (VBECURP2's CRTC 0x38–0x3A readback probes and VBECURQ's
  GE-state session); the MMIO-toggle bracket is the named
  fallback if the legacy route fails there.
- **Per-family legs.** VBESTART (display start + WAIT),
  VBESCAN (adoption + invalidation), VBEPAL (palette set +
  the DAC switch question), VBEPM (attended power round-trip)
  each flip exactly their family's proof flag, in a later
  minor, only on collected evidence.
- **Scheduled-flip proof.** The CRTC start latch behaviour
  must be proven on silicon before `VBE_DS_SCHEDULED` can be
  defined; until then the flag stays reserved-must-be-zero.

Client prep: VBECORQ (`crates/cbprobe/asm/vbecorq.asm`,
VBECORQ.COM sha256
`bdb7da4f7fabf6f220300cdb5ef90c0bd13f7b25fd50200d327bbaae1ba83669`)
branches on the provider ABI — dispatched audit on 1.3+,
real-mode degrade audit below it. Its QEMU smoke pins the
gate-built v1.2 JLM and passes the degrade path 6/6 (ops 20–31
all UNSUPPORTED, failures=0); the dispatched expectation set is
written into the smoke and activates when the pin moves to a
gate-built v1.3 JLM. Not merged.

### Phase 4 gate build (2026-12-01): v1.3 pinned, QEMU dispatched set green

The Docker gate build for `feat/vbe-core-ops` at `f4cb8fb`
ran on the standard gate image and passed end to end:
ferric-vbe and cbprobe both exit 0; guardrails green in-build
(386 purity 4,709 instructions, asm purity, read-only). Host
suite re-run against the same tree: 81 green (abi 15 +
ferric-vbe 66); i386 `cargo check` clean.

Pinned artifacts (in the review tree's `out/`):

- `VBE-V13.JLM` — 31,232 B, sha256
  `ea3d73d885aba529fe3d84b4d266ac5ff9b6a236d45a6ac0877e7bed378f4877`.
- `VBECORQ.COM` — 9,248 B, sha256
  `bdb7da4f7fabf6f220300cdb5ef90c0bd13f7b25fd50200d327bbaae1ba83669`,
  byte-identical to the sandbox build recorded above.

QEMU smokes against the gate-built VBE-V13.JLM (pins swapped
per each smoke's convention and restored hash-verified
afterwards):

- **VBECORQ dispatched set: 7/7 PASS.** The pin moved to
  VBE-V13.JLM and the smoke took its dispatched branch for the
  first time: abi=00010003, WindowControl answers its
  deliberate INVALID_MODE (3), the register families refuse
  UNSUPPORTED (6), the power family refuses NOT_CONFIGURED
  (2), GetPaletteData refuses UNSUPPORTED (6), release and
  post-release answers as designed, failures=0.
- **VBECURQ degrade: 11/11 PASS** against VBE-V13.JLM — the
  v1.2 cursor expectations (cap bit clear without a Trident,
  probe acquire UNSUPPORTED, sequence skipped) hold unchanged
  under the v1.3 provider.
- **VBESURF: 12/12 PASS** against VBE-V13.JLM — surface ops
  unregressed by the v1.3 wiring.
- **Relaxed-gate regressions: PASS.** VBEUPTST (4/4, op 7
  exercised and verified) and VBESCRL2 (8/8, all sections
  pixel-clean) against VBE-V13.JLM, using throwaway client
  copies whose only change is the ABI gate constant
  (0x00010000 → 0x00010003, one byte in each binary); the
  pinned clients and every swapped pin were restored and
  hash-verified.

What this does not change: no cap bit is advertised and no
silicon claim is made. The per-family legs (VBESTART,
VBESCAN, VBEPAL, VBEPM) remain the only route to lighting
the five cap bits, exactly as the silicon-gates list above
states.

### Phase 4 leg clients (2026-12-01): built, QEMU refusal profile green

The four leg clients are written in the VBECORQ idiom
(`crates/cbprobe/asm/vbe{start,scan,pal,pm}.asm`), each
requiring ABI >= 0x00010003 (VBECORQ owns the pre-1.3
degrade audit), each logging per-op result codes and ending
failures=0, each restoring every state it changes. Sandbox
builds (the gate build re-pins them before any silicon run):

- `VBESTART.COM` — 9,984 B, sha256
  `40a185303ca2489dec63245d9d468de80be262f3d1307af9d7be131997ecaf7b`.
  Ops 0x14/0x15: paints two full-screen page patterns
  (red/white vertical stripes on page 0, blue/yellow
  horizontal on page 1), flips to page 1 with a ~3 s pause,
  GetDisplayStart must read the set offset back with no flip
  pending, back to 0. Negatives: SCHEDULED and unknown flag
  bits -> INVALID_RECT (flag validation precedes the
  controller check, so both hold in both worlds); misaligned
  offset -> INVALID_RECT on hardware, UNSUPPORTED without a
  controller. Cursor obligation: with cap bit 9 set it
  acquires a cursor session and requires the smallest
  exposing display start to be refused INVALID_RECT; the
  exposing start is derived client-side from mode geometry
  (page-rounded frame 962,560 B; reservation end
  min(scanout_end, 4 MiB - 4096) - 1024 = 4,189,184;
  reservation page 4 at 3,850,240; smallest exposing start
  2,890,244) and printed (obpage=) for audit. With bit 9
  clear it probes one acquire for the fail-closed refusal
  (NOT_CONFIGURED on a probed controller, UNSUPPORTED with
  none) and leaves the obligation at its not-run sentinel.
- `VBESCAN.COM` — 9,440 B, sha256
  `840efe59395bb9618f1742f1ffda788f1086569257e1e0d9fb4e7be721868754`.
  Ops 0x16/0x17, two sessions. Session A: baseline
  CreateSurface, Get (firmware pitch verbatim on hardware),
  Set to 1024 px (write-backs must be the hardware actuals,
  2048/1024), adoption proof — Get reads the adopted pitch,
  CreateSurface answers NOT_CONFIGURED (arena invalidated),
  a FillRect + Upload read back through the client's own
  LFB mapping at the new pitch with zero mismatches — then
  restore to 800 px, re-verify, re-configure the arena,
  surfaces live again. Session B re-SetLfbs with
  lfb_size = 1,200,000 (frame fits, the widened page does
  not): the same Set must answer UNSUPPORTED by the
  page-fit rule alone, bracketed by Gets that prove the
  pitch did not move.
- `VBEPAL.COM` — 9,376 B, sha256
  `68d1f7f998e64a33db9073103567c56a2e104d016586174d83c3a081b5dfe4c7`.
  Ops 0x18/0x19 + 0x1A/0x1B in mode 0103 (800x600x8):
  eight colour bands + a 64-step gradient strip painted by
  index, SetPaletteData for bars and ramp, SetDacFormat(8)
  whose write-back is the arbitration (the documented live
  route answers actual=6; an actual=8 fails the leg loudly
  with dac8a=8 in the log as the finding), GetDacFormat
  must agree with the write-back, sub-6 request clamps to
  6 with truthful write-back. Negatives: SECONDARY ->
  UNSUPPORTED, range violation -> INVALID_RECT on
  hardware, GetPaletteData -> UNSUPPORTED (ruled
  set-only). Restores a grey-ramp palette and DAC 6.
- `VBEPM.COM` — 4,016 B, sha256
  `386fa2f9e90eff8dc26c8f939e9bee34359f74aca2cefcc9a7c81d07827813e8`.
  Ops 0x1E/0x1F, real-mode only (no mode, no DPMI — the
  family needs only a probed controller). GetPowerState
  first, mask logged verbatim; cap bit 14 must agree with
  the mask (bit set iff mask nonzero) and pm_version must
  be 0x10. Mask 0 is the verdict: nothing else is
  attempted. Otherwise refusal probes first (undefined
  state -> INVALID_RECT; reduced-on -> UNSUPPORTED when
  unadvertised; both refused before any register write),
  then each advertised state among {1, 2, 4, 8} is set
  with a ~3 s pause and returned to On, and the client
  ends with an unconditional On + Get (current must be 0).

Route-proof flag mechanism: the five `*_ROUTE_PROVEN`
constants are now `cfg!(feature = ...)` on new Cargo
features `qual-display-start`, `qual-scanline`, `qual-dac`,
`qual-palette`, `qual-power` (aggregate `qual-all`), all
default OFF — the shipped build stays dark, and a
qualification build is a flags-on build of otherwise
identical source, so a leg's verdict transfers to the
shipped source unchanged. Host suite: 81/81 green in the
default configuration and 81/81 with `--all-features`; the
one configuration-sensitive test now asserts each Phase 4
cap bit equals its flag's value. A throwaway probe test
(not committed) confirmed the constants flip per feature.
The landing sequence per family is therefore: gate-build
the provider with the family's `qual-*` feature enabled ->
run the leg on silicon -> on a pass, move the feature into
`default` in `crates/ferric-vbe/Cargo.toml` (one line) and
the cap bit ships.

QEMU smokes (`qemu_vbe{start,scan,pal,pm}_smoke.py`)
against the gate-built VBE-V13.JLM, flags off: **all four
PASS** — VBEPM 7/7, VBESTART 7/7, VBESCAN 7/7, VBEPAL 7/7,
each asserting the refusal profile VBECORQ verified (the
families refuse UNSUPPORTED with no controller, the
flag-ordering refusals still answer INVALID_RECT, caps
dark, state restored, failures=0). The smokes caught two
real client bugs before any silicon run: VBESTART's probe
acquire expected NOT_CONFIGURED in both worlds (without a
controller the refusal is UNSUPPORTED — the VBECURQ QEMU
evidence said so all along), and an EAX-clobber in
VBESCAN's scanline-set check plus four sites in VBEPAL
(write-back reads landed between the result-code store and
its expect2 check, so the check compared the write-back,
not the rc — it would have failed on silicon too). Both
fixed; the pinned JLM and base image were re-verified
untouched after the runs. Environment note: the sandbox
had lost its QEMU/mtools install; the smokes ran under a
local-prefix QEMU 8.2.2 (the noble package version,
assembled from the distribution .debs under
`~/workspace/tools/qemu-local`), not the apt install.

Draft silicon package (in the worktree's `out/`, not
staged anywhere): `RUNP4.BAT` (259 B, sha256
`a33cedb93b56ce455ffbc6c336d804e0d757a5001838fec9d21c1d335f2d37aa`)
JLOADs VBE.JLM into P4.LOG, then runs VBESTART, VBESCAN,
VBEPAL, VBEPM into VSTART.LOG, VSCAN.LOG, VPAL.LOG,
VPM.LOG and marks P4_DONE. Staging list for `C:\VP4`:
VBE-V13.JLM (as VBE.JLM), VBESTART.COM, VBESCAN.COM,
VBEPAL.COM, VBEPM.COM, RUNP4.BAT. The qualification build
(flags-on provider) is a separate gate stage and is not
part of this package.

Three disagreements between the design doc and this
branch's implementation, recorded for the silicon runs:

1. **The provider does not implement the cursor
   obligation.** `set_display_start_impl` validates
   alignment, the 20-bit field, and full-page fit only —
   no reservation-exposure refusal. The obligation text
   lives on `feat/vbe-phase2-3` (cursor amendment), which
   is not an ancestor of this branch. Against this
   branch's provider on silicon, VBESTART's obligation
   check records a failure by design: the leg is the
   missing check's test.
2. **The arena here is pre-amendment.** Cap bit 9 follows
   the first-fit `reserve_region` at the arena start, so
   for mode 0114 with the derived arena (offset
   16,363,520, past the cursor limit) no reservation is
   held and the obligation check stays unreachable in
   this mode until the phase2-3 amendment merges into
   this line. VBESTART's tail-reservation derivation is
   written against the amended rule, which is the rule
   that will be in force when the check can bite.
3. **The DAC leg arbitrates less than the family name
   suggests.** The live route's `dac_max_bits` is 6 by
   construction (`LegacyCoreRegs::new`; `set_dac_width`
   is a documented no-op), so VBEPAL proves the palette
   write route and the truthful-write-back behaviour; it
   cannot prove an 8-bit DAC switch on this provider.
   Its log fields (dac8a=, dgsw=) keep that unambiguous.

### Phase 4 merge + cursor-obligation refusal (2026-12-01)

`feat/vbe-phase2-3` (head `1d6f971`) is merged into this
line (merge `86ba919`), closing disagreements 1 and 2
above:

- In: the cursor flip-pool-tail amendment (`d954129` —
  the arena now places the reservation via
  `reserve_scanout_tail`; the first-fit `reserve_region`
  is gone), the release_hw CRTC 0x39 legacy-port RMW fix
  (`ffdeaa4`), VBECURQ2 (`fce49c6`), and the phase2-3
  gate record. The Phase 4 ops, `qual-*` features, and
  leg clients are unchanged.
- Conflicts: one textual conflict (cbprobe/build.sh —
  resolved as the union of both branches' client lists);
  PLAN.md, lib.rs, and trident_2d.rs auto-merged and
  were verified semantically (configure_arena_impl
  places the tail reservation; both release_hw call
  sites pass the legacy-port bus). Host suite at the
  merge: 83 green (abi 15 + ferric-vbe 68) in both the
  default and --all-features configurations; i386
  check clean.

Disagreement 1 is closed by implementation, not just by
the merge (`c2eec8a`): `set_display_start_impl` now
refuses, with VBE_ERR_INVALID_RECT, any start whose
visible frame reaches the page containing the held
cursor reservation. The page is the page-rounded frame
(pitch × height rounded up to 4096); the refused span
covers the reservation's whole extent,
[floor(region_start/page)·page,
floor((region_end−1)/page)·page + page), and exposure
is interval intersection with the visible frame
[offset, offset+frame). The check sits in validation,
after the full-page fit check and before any GE sync or
register write, so a refusal changes nothing — tracked
start included. With no reservation held (arena
unconfigured or invalidated, e.g. by pitch adoption),
behaviour is exactly as before. The provider test
`display_start_refuses_starts_exposing_the_cursor_reservation_page`
proves the matrix on a three-page fixture (reservation
[35840, 36864) inside page 2): pages 0/1 and the
boundary start ending four bytes short of page 2 are
accepted; the straddling start and page 2 itself are
refused with no register writes and the tracked start
untouched; the no-reservation control accepts the same
offsets. Host suite: 84 green (abi 15 + ferric-vbe 69),
both configurations.

The four leg smokes were re-run against a locally built
JLM from this tree at `c2eec8a` (31,232 B, sha256
`3f48c77b…` — a local toolchain build, not a gate pin):
VBESTART, VBESCAN, VBEPAL, and VBEPM each PASS 7/7 with
the flags-off refusal profile unchanged. Pinned
artifacts in out/ were not touched (VBE-V13.JLM
`ea3d73d8…` and the four leg clients re-verified by
hash afterwards). VBESTART's obligation check itself
still awaits its silicon run: under QEMU there is no
Trident, so the check stays at its not-run sentinel
here by design.

## Phase 5 — Complete the proven BladeXP acceleration set

From tridentfb and X.Org xf86-video-trident (the sources the
existing register work already cites):

Proven on this chip, currently missing:
1. **Full ROP3 on fill and copy.** Both reference drivers pass an
   arbitrary ROP3 byte to 0x2127; the DOS driver restricts fill
   to PATCOPY/SRCCOPY and copy to SRCCOPY. Accept the full byte
   in both engines (software engine implements the 16 binary
   ROP2-class ops at minimum; document the mapping), with
   per-ROP pixel-proof tests against a scalar reference.
2. **Monochrome 8×8 pattern fill.** X.Org only, but shipped and
   registered: pattern bits at 0x2180/0x2184, FG 0x2158, BG
   0x215C (or transparent via DRAWFLAG bit 12), PATMONO 0x0020.
   The one clearly-proven hardware feature beyond fill+copy.
3. **Lines as fills** — the reference drivers accelerate
   horizontal/vertical lines as 1-pixel SOLIDFILLs; expose a
   Line op that does exactly that (no fake Bresenham claim).

Experiments, not ports (register code exists in X.Org only
inside `#if 0` "TO DO / Needs fixing" blocks — silicon may or
may not cooperate): Bresenham + dashed lines (GE_BRESLINE 0x04,
GER_STYLE 0x2144), SRCMONO colour expansion (host-to-screen mono
blit via the 0x2160 data port — this is the hardware form of
glyph upload). Each gets a time-boxed DynaBook bring-up with a
pixel-proof; failure parks it with the evidence recorded.
No evidence on this chip, do not attempt: hardware clipping
rectangles (96xx-only per the register map; both reference
drivers clip in software — the driver already validates full
rects, keep that), trapezoids/ellipses (96xx-only commands),
EXA-style compositing (no EXA exists for the 8820 at all).

Also resolve the standing OPER question (review residual risk):
fill leaves OPER = eng_oper|0x40 and blit never writes OPER, so
blit register state depends on history. On silicon: run the
blit-after-fill pixel proof; then make blit write OPER
explicitly, matching whichever behaviour the proof supports,
and add the sequence to the register tests.

### Phase 5 implementation record (2026-12-01, branch `feat/vbe-phase5`)

Host-side implementation complete; the silicon leg is the
remaining gate. Commits: `babaa24` (ABI v1.4 contract),
`77d758b` (software engine), `7c4568e` (BladeXP GE), `33822c2`
(provider, dispatchers, arena), `f4c6488` (VBEACCQ + smoke),
plus this record. The standing OPER question above was already
closed by events before this phase started: it was the
down-scroll silicon bug, fixed in v1.0 (blit and configure both
program OPER with the 0x40 bit) and silicon-proven; nothing in
this phase reopens it.

Design decisions, and why:

- **One ABI minor bump, v1.4 (`0x0001_0004`).** ROP3 needed no
  layout change: the `rop` fields on FillRect/BitBlt/
  BlitSurface already exist and are u32. Two new ops:
  PatternFill `0x20` (new 28-byte request — no frozen layout
  could honestly carry two colours, two pattern dwords and
  flags) and DrawLine `0x21` (16-byte request). v1.3 clients
  are unaffected: every layout they use is byte-identical.
- **rop field semantics.** 0 keeps its v1.0 meaning — the op's
  default shorthand (PATCOPY for fill/line, SRCCOPY for blit) —
  because 0 was already spoken for in v1.0; literal BLACKNESS
  (ROP3 0x00) is spelled as a PATCOPY fill of colour 0, the
  same pixels by the truth table. Every other value up to 0xFF
  is the literal ROP3 byte; bits above bit 7 are refused
  (`VBE_ERR_UNSUPPORTED` from the drawing engines,
  `VBE_ERR_INVALID_RECT` from the arena's own validation — each
  path keeps its established error flavour).
- **Operand convention, fixed in the ABI docs.** Result bit =
  bit `(P<<2)|(S<<1)|D` of the byte, applied bitwise over the
  stored pixel representation. Fill/line: P = colour and S is
  tied to P (there is no source rectangle; S:=P is also what
  makes the v1.0-accepted SRCCOPY-on-fill identical to
  PATCOPY, as both engines always treated it). Blit: S =
  source, D = destination, P = all-ones — the ABI has no brush
  state, and every ROP2-class code is P-independent, so the
  convention is observable only for deliberately ternary
  codes. The GE blit additionally programs FG = 0xFFFF_FFFF
  beside the ROP write, so if the hardware takes a pattern
  input in screen-to-screen mode it sees the defined operand;
  VBEACCQ's PATCOPY probe (patval=) arbitrates what the GE
  actually feeds.
- **Software engine.** `rop3_apply` evaluates the byte by its
  minterm expansion, confined to the stored pixel width; it is
  the crate's scalar reference. PATCOPY/SRCCOPY keep their fast
  paths; other bytes take per-pixel paths, and the blit's
  iteration preserves the snapshot semantics the memmove paths
  guarantee (rows bottom-up / columns right-to-left). A
  self-copy is a no-op only under SRCCOPY — the one byte whose
  truth table says so — in both engines and in the provider's
  BitBlt wrapper, whose unconditional self-copy short-circuit
  had to be narrowed to match. Overlapping ROP blits on the GE
  inherit the direction-flag discipline SRCCOPY was proven
  with; the software engine remains the definition.
- **Pattern fill.** The two pattern dwords are the GE pattern
  registers verbatim (rows 0..=3 in `pattern_lo`, 4..=7 in
  `pattern_hi`, one byte per row lowest-first, bit 7 =
  leftmost pixel — the cursor image's existing convention).
  Anchoring is to the framebuffer origin, never the rectangle,
  so adjacent fills tile seamlessly; the layout lives in one
  place (`VbePatternFillReq::pattern_bit`) shared by the
  software engine and the tests. Flag bit 0 =
  transparent background; all other flag bits must be zero in
  v1.4. No rop field by design — the expansion is the whole
  operation. GE sequence mirrors fill_rect (PATTERN_LO/HI, FG,
  BG, ROP = PATCOPY, DRAW_MODE = SOLIDFILL | PATMONO 0x0020 |
  transparent 0x1000, DIM, DST, COMMAND, OPER).
- **DrawLine.** Normalization lives in the ABI
  (`to_fill_req`): horizontal/vertical/point become the
  inclusive 1-pixel fill; a diagonal is `VBE_ERR_INVALID_RECT`,
  documented in the op's own docs. No clipping — an
  out-of-mode endpoint refuses whole through the fill's bounds
  validation, per this plan's standing rule. The provider
  reuses the fill dispatch body (`fill_rect_run`).
- **BlitSurface inherits ROP3.** The arena's two rop gates
  (which restricted surface blits to SRCCOPY) now refuse only
  non-byte fields; the GE plan passes the byte through and
  `blit_to_visible` evaluates non-copy ROPs per pixel with the
  reference over its disjoint slices.
- **Cap bits + features, Phase 4 pattern exactly.**
  `VBE_CAP_ROP3 = 1<<15`, `VBE_CAP_PATTERN_FILL = 1<<16`,
  `VBE_CAP_DRAW_LINE = 1<<17`; features `qual-rop3`,
  `qual-pattern-fill`, `qual-line` (in `qual-all`) gate
  `*_ROUTE_PROVEN` constants that gate only the bits. All three
  stay dark in the shipped build until VBEACCQ passes on
  silicon.

Experiments — bring-up design (no implementation in this
pass, per the phase ruling):

- **Bresenham + dashed lines (GE_BRESLINE 0x04, GER_STYLE
  0x2144).** One attended DynaBook session, time-boxed at two
  hours of machine time including at most one client rebuild.
  A throwaway probe client (not a shipped op) programs the
  `#if 0` sequences for a battery of slopes (shallow, steep,
  negative, axis) and compares VRAM readback pixel-for-pixel
  against the CPU Bresenham set for the same endpoints; the
  dashed variant must additionally show style continuity
  across a multi-segment polyline. Pass = every slope's pixel
  set exact and the style register demonstrably advancing.
  Park criteria: the command does not execute, the pixel set
  differs from the reference set on any slope, or GER_STYLE
  writes have no observable effect — park with the probe log
  recorded here, no second session without new evidence.
- **SRCMONO colour expansion (data port 0x2160).** One
  attended session, same two-hour box. The probe streams a
  known mono bitmap (asymmetric, byte- and word-aligned
  variants) through the port per the `#if 0` code and reads
  back the expanded rectangle: set bits must be FG, clear
  bits BG (or untouched in the transparent form), pixel-exact
  against the software expansion of the same bitmap. Pass =
  exact expansion for both alignments. Park criteria: the
  port does not accept or stream data as the disabled code
  implies, or the expansion is not pixel-identical — park
  with evidence; glyph upload stays on the negotiated-upload
  path, which already works.

Verification:

- Host suite **97 green in both configurations** (default and
  `--all-features`): abi 18, ferric-vbe 79 — up from the
  84-test baseline (abi +3, ferric-vbe +10). i386
  `cargo check` clean; asm purity and read-only/INT21
  guardrails PASS. The ROP3 proofs run against an independent
  bit-by-bit truth-table reference written in the tests: every
  literal ROP3 byte for fill and blit at 8/16/24/32bpp, the
  sixteen ROP2-class codes as their named boolean functions,
  overlapping ROP blits in all shift directions, pattern
  opaque/transparent/tiling, and the GE register sequences.
- **VBEACCQ.COM: 10,528 B, sha256
  `0b28d23425c93e62727d81358dc1c1c59bd1e7dc6243bc473fe977f5c1181511`.**
  Combined client by design: the three families share one mode
  session and one readback discipline, and the log keeps a
  named field set per family (rf_/rb_/rp_ for ROP3, pf_/pt_
  for pattern, l* for lines), so per-family verdicts stay
  unambiguous. QEMU smoke `qemu_vbeaccq_smoke.py` **PASS 8/8**
  against the locally built JLM from this branch — **VBE.JLM
  33,792 B, sha256
  `f6e83b95cb5b8cf7cf95e1a5a97a3d5f0762fdd45db458be7599c288880d2b1a`
  (local build, not a gate pin)**; the smoke's pin moves to
  the gate artifact when the gate build runs. Under QEMU:
  abi=00010004, backend=1, caps 0/0/0, all mismatch counts 0,
  patval=65535, rbad=6, pfbad=4, ld=4, failures=0. (Smoke run
  against the system QEMU 8.2.2 Ubuntu build: the extract-only
  local-prefix QEMU now aborts on the system install's foreign
  modules; same upstream version.)
- Remaining: the gate build of this branch (new pin), then
  the VBEACCQ silicon leg in an attended window. The leg's
  open questions are the ones host proofs cannot reach: the
  GE's ROP3 pass-through on real registers, its pattern
  anchoring (the ABI's origin rule vs whatever the hardware
  does), and its pattern-operand source for ternary blits
  (patval=). On a pass, each family's feature moves into
  `default` in a follow-up change, as with Phase 4.

Where the reference evidence and this codebase disagreed:

- The reference drivers pass the ROP3 byte through and never
  state an operand convention — on Windows the brush is real
  state, here there is none, so the ABI had to fix one (above)
  rather than inherit one.
- Nothing in either reference source states the GE's pattern
  anchoring or its screen-to-screen pattern-operand source.
  Both are recorded as silicon questions for the leg instead
  of being assumed from the register map.
- The codebase's own arena gates and BitBlt wrapper
  contradicted the v1.4 field semantics (SRCCOPY-only surface
  blits; unconditional self-copy no-op); both were narrowed to
  the documented semantics in this phase, with tests.

### Phase 5 gate build (2026-12-01): v1.4 pinned, full smoke set green

Gate build of this branch at `d4aac00` (the branch head at
build time; it has since advanced by the smoke-expectation
commits `d94c731` and `0b72bca`, which touch only QEMU smoke
scripts, not built artifacts) in the Docker gate (image
`ferric-dos-build:gate1` `3cf83690…`) on LAZYDOG: bundle
sha256 `0bacd499…` (904,137 B) verified identical after
transfer, tree `luna-gates\vbe-phase5` cloned with
`core.autocrlf=false`, HEAD verified. ferric-vbe exit=0,
cbprobe exit=0, overall exit=0 (receipts
`out/vbe-phase5-gate-output.log` +
`out/vbe-phase5-gate-result.txt`). In-build guardrails:
386 purity (5,468 instructions), asm purity, read-only —
all PASS. Host suite 97 green in both configurations
(abi 18 + ferric-vbe 79, default and `--all-features`).
Scratch tree and transferred bundle removed afterwards,
removal verified.

Pin: `out/VBE-V14.JLM`, 33,792 B, sha256
`c721d83d75d98178be27200095f876135b0e766622d5338f3f0103b7df4dbba3`.
The gate JLM differs from the sandbox local build
(`f6e83b95…`) in exactly 2 of 33,792 bytes; the gate build
is canonical. All six gate-built clients are byte-identical
to their sandbox pins: VBESTART `40a18530…`, VBESCAN
`840efe59…`, VBEPAL `68d1f7f9…`, VBEPM `386fa2f9…`,
VBEACCQ `0b28d234…`, VBECORQ `bdb7da4f…`.

QEMU smokes against the gate pin (local-prefix QEMU
8.2.2): VBECORQ dispatched set 7/7 — the first activation
of the v1.4 expectations (`d94c731`: the v1.4 bump did not
change ops 0x14–0x1F, so the v1.3 expectation sets carry
over; only the asserted ABI string advanced); the four
Phase 4 leg smokes 7/7 each after the same expectation
advance and pin move (`0b72bca`); VBEACCQ 8/8; VBESURF
12/12; VBECURQ degrade path 11/11; relaxed-gate VBEUPTST
4/4 and VBESCRL2 8/8 (the pinned clients refuse non-1.0
ABIs at their own gates by design; the relaxed copies
differ from the pins in exactly one byte, the ABI
immediate's low byte). Every temporary pin swap was
restored and hash-verified afterwards.

Silicon packages **staged** (adapter `stage()` path,
PUT + on-machine HASH per artifact, nothing executed, no
reboot): `C:\VP4` (gate VBE.JLM `c721d83d…`, the four
gate-built leg clients, RUNP4.BAT `a33cedb9…`) and
`C:\VP5` (gate VBE.JLM, gate-built VBEACCQ.COM
`0b28d234…`, RUNP5.BAT `1334058e…`, 145 B) — staging
completed 2026-12-01 ~11:31 AST after a first attempt
found AGENTD not answering on the LAN. The console
window runs are the remainder: RUNP4.BAT and RUNP5.BAT,
alongside the CRASHLOG package already at `C:\CL`. On a
family's silicon pass its `qual-*` feature moves into
`default`, as with Phase 4.

### Silicon console window (2026-12-01): Phase 4 legs pass, Phase 5 leg times out, CLDPROBE answers EDD

One console window ran all three staged packages against
the gate-built VBE-V14.JLM. Logs in `out/`, collected
byte-identical via AGENTD.

**CLDPROBE** (`CLDPROBE.TXT`, sha256 `82f56277…`):
`EDD_PRESENT=1`, `EDD_VERSION=21`, `EDD_SECTORS=39062520`,
CHS 1024/255/63. The DynaBook BIOS has INT 13h extensions
(EDD 2.1) — CRASHLOG's open Q3 is answered, and CRASHSET
arms through the EDD path. The CRASHSET + FLTGEN sequence
is the remaining CRASHLOG leg.

**Phase 4 legs — all pass, failures=0 everywhere:**

- `VSTART.LOG` (`84318cee…`): display-start PASS.
  Set/Get work on the CRTC path; SCHEDULED, unknown-flag,
  and misaligned starts all refused INVALID_RECT(4); the
  cursor-obligation check fired exactly as derived — the
  exposing start refused INVALID_RECT with
  `obpage=3850240`, cursor released cleanly afterwards.
- `VSCAN.LOG` (`5ed2ad64…`): scanline PASS. Adoption to
  2048 bytes / 1024 px with truthful write-backs, arena
  invalidation on adoption (CreateSurface →
  NOT_CONFIGURED), pixel-exact fill + upload at the
  adopted pitch (`geomis=0`), clean restore, and the
  page-fit refusal (UNSUPPORTED) with the pitch never
  moving.
- `VPAL.LOG` (`fbdb549e…`): palette PASS —
  SetPaletteData lands on hardware; SECONDARY →
  UNSUPPORTED, range violation → INVALID_RECT,
  GetPaletteData → UNSUPPORTED (set-only, as ruled).
  DAC: SetDacFormat(8) accepted with a truthful write-back
  of 6; the route is honest but no 8-bit switch exists on
  this provider (DAC width 6 by construction).
- `VPM.LOG` (`331ae7b1…`): power verdict **mask=0**
  (`pmver=16` as designed, every attempt at the not-run
  sentinel). No states exist to advertise.

Feature flips (`c2aade7`): `qual-display-start`,
`qual-scanline`, and `qual-palette` moved into `default`.
`qual-dac` stays dark (nothing to advertise) and
`qual-power` stays dark (mask 0). Unshipped until the
next gate build.

**Phase 5 leg — FAILED on silicon.** `VACC.LOG`
(`6a1d6bd9…`): every Phase 5 op returned **HW_TIMEOUT
(7)** with pixel mismatches (`rf_mm=960`, `rb_mm=768`,
`rp_mm=128`, `pf_mm=273`, `pt_mm=38`, `l_mm=184`;
`failures=26`). The same client passed 8/8 against the
software engine in QEMU, and GE fills served VBESCAN in
the same console window, so the engine and the JLM are
broadly healthy; the timeout is specific to the Phase 5
op set's first silicon contact. First diagnosis fork:
whether one op wedges the engine and the rest cascade,
or each times out independently — the client's call
order against the GE command sequences decides it. No
Phase 5 feature lit; cap bits 15/16/17 stay dark.

**Phase 5 diagnosis and fix (same day).** The uniform
timeout was one genuine wedge plus the provider's fault
latch, proven by the mismatch arithmetic: `rf_mm` 960 =
5 × 192 (the 0xF0 fill case pixel-correct, five cases
never executed), `rb_mm` 768 = 6 × 128 (no blit
executed), `patval` read back the client's staged
destination word verbatim (the probe blit never ran),
`pf_mm` 273 = the whole pattern rect. The one genuine
event is the second fill case, **rop 0xCC (SRCCOPY) in
SOLIDFILL**: in that draw mode the GE has no framebuffer
source to feed an S-dependent truth table, and the
command never retires. Everything after it — including
the validation-only `rbad` probe, which the latched
fault answers with HW_TIMEOUT before validation — never
reached the engine. **The blit, pattern-fill, and line
families were never actually exercised on silicon in
this session; their verdicts remain open.**

Fix (`56e20f6`): the ABI already defines a fill's source
operand as the pattern (S := P), which is what the
software engine computes. `rop3_fill_reduced` rewrites
any byte into the S-independent byte computing the same
function under that convention (0xCC → 0xF0, 0x66 →
0x5A), and the GE fill path programs the reduced byte;
blits keep the verbatim byte. Proven host-side by a
256-byte property test against the scalar reference and
pinned GE register sequences; host suite 98 green in
both configurations. The VBEACCQ re-run against the
next gate build (which also carries the Phase 4 feature
flips, `c2aade7`) is the arbitrating silicon run for the
fix and for the three untested families.

**Fix gate build (2026-12-01).** `feat/vbe-phase5` at
`3fe8c70` (flips `c2aade7` + fix `56e20f6`) gate-built on
LAZYDOG: **VBE-V14B.JLM, 33,792 B, sha256 `f2d740ee…`**;
gate-built clients byte-identical to their pins;
guardrails PASS; host suite 98 green in both
configurations. QEMU smokes against the gate pin all
PASS (VBECORQ dispatched set, the four leg smokes,
VBEACCQ, VBESURF, VBECURQ degrade, relaxed-gate
VBEUPTST and VBESCRL2). `C:\VP5` re-staged with the new
pin (adapter stage(), on-machine HASH-verified). The
VBEACCQ re-run is the remaining silicon step: it
arbitrates the fill fix and gives the blit,
pattern-fill, and line families their first real
silicon contact. Receipts:
`out/vbe-phase5-fix-gate-output.log` / `-result.txt`.

**Silicon re-run and the pattern verdict (2026-12-01).**
First re-run attempt invalid: the morning's v1.4 JLM was
still resident, JLOAD refused the new file, and the log
came back byte-identical to the failed run — caught by
the hash, not by eye. After a one-time reboot the new
build really loaded (`P5.LOG`: "loaded successfully")
and the leg arbitrated (`VACC.LOG` `4e7f3a0c…`):
**fills pixel-exact** (`rf_mm=0` — the reduced-ROP fix
confirmed on the GE), **blits pixel-exact** (`rb_mm=0`,
`patval=65535`), **lines exact** (`l_mm=0`, diagonal
refused 4), refusals correct — and **pattern fill wrong
in a new way**: `pf_mm=53`, `pt_mm=53` of 273, ops
accepted. Transform analysis against the client's
framebuffer-anchored model: columns, bit order, and the
anchor are exact; the GE consumes the pattern rows
bottom-up — rendered row at framebuffer y is ABI row
(-y) mod 8, the one transform family matching 53
exactly. Fix on this branch: `pattern_upload_dwords` in
`trident_2d.rs` uploads the rows as [0, 7, 6, 5, 4, 3,
2, 1], cancelling the reversal (host-tested against the
leg's own pattern). Because a diagonal cannot separate
row reversal from its look-alikes, the client gains a
**pf2 case** — an asymmetric corner glyph (rows FE 02
02 02 / 00 00 00 00) whose image moves under any
reversal, transpose, or phase error; QEMU-validated
against the software engine, new client pin
`f0492fa6…`. Flips by the leg's evidence:
`qual-rop3` and `qual-line` moved into `default`;
`qual-pattern-fill` stays dark until the pf2 re-run
lands clean. Host suite 99 green in both
configurations. Remaining: one gate build (flips +
pattern fix + pf2 client), `C:\VP5` re-stage, one
console re-run.

**Pattern close-out gate build (2026-12-01).**
`feat/vbe-phase5` at `96af013` (flips `a33f291` + pf2
client `36c55f2`) gate-built on LAZYDOG: **VBE-V14C.JLM,
33,792 B, sha256 `23aec66c…`**; the gate-built pf2
client is byte-identical to the local build
(`f0492fa6…`). QEMU smokes against the gate pin all
PASS after the four leg/accq smokes' cap expectations
followed the flips (`7a3ddbf`: the flipped families'
caps now read 1 under QEMU too — the advertisement is
a build property; the families still refuse 6 on the
software engine). `C:\VP5` re-staged with the new JLM
and client (adapter stage(), on-machine HASH-verified)
and the machine rebooted once, so the re-run loads the
new build in a fresh boot. The re-run's pf/pf2 counts
are the pattern family's last open verdict; a clean
landing flips `qual-pattern-fill` into `default`.
Receipts: `out/vbe-phase5-pf2-gate-output.log` /
`-result.txt`.

**Pattern DRAW_MODE gate build (2026-12-01).**
`feat/vbe-phase5` at `116d93c` (DRAW_MODE fix
`32b68c0` + PD dump client `116d93c`) gate-built on
LAZYDOG: **VBE-V14D.JLM, 33,792 B, sha256
`191d4a9c…`**; the gate-built client is byte-identical
to the local build (`7879afc1…`). Full QEMU smoke set
PASS against the gate pin. `C:\VP5` re-staged with
both (adapter stage(), on-machine HASH-verified) and
the machine rebooted once for a fresh-boot run. The
re-run's log carries the PD1/PD2 bitmap lines: if the
pattern counts land at zero the X.Org DRAW_MODE form
was the defect and `qual-pattern-fill` flips; if not,
the bitmaps show the GE's actual rendering directly.
Receipts: `out/vbe-phase5-xaa-gate-output.log` /
`-result.txt`.

**Pattern silicon verdict + the flip (2026-12-01).**
The VBE-V14D re-run (VACC.LOG `1e3e29d1…`) landed the
pattern family **pixel-exact**: pf/pt/pf2 all zero,
and the PD1/PD2 bitmap lines are identical to the
software model tile for tile. The defect was the
DRAW_MODE form — SOLIDFILL present and the X.Org
bits 18-20 missing distorted the GE's pattern
expansion in a way no upload permutation could
cancel (both upload orders produced the same count);
the proven driver's exact form renders it straight.
`qual-pattern-fill` is flipped into `default`
(`41e2146`), so every Phase 5 family now advertises;
the flip takes effect at the next gate build.
**Phase 5 qualification is closed.** One open quirk,
blit-side and not part of the fill family: the
client's synthetic PATCOPY-blit probe (pattern operand
via the FG register) read rp_mm=8 in the V14C and
V14D runs after reading 0 in the V14B run, while every
P-dependent blit ROP in the rb set stayed pixel-exact
in all runs — recorded here for its own look; it does
not gate the fill family.

Package note: `P5.LOG` shows JLOAD reporting the v1.4
JLM already loaded — RUNP4's load was still resident and
both packages carry the identical gate build; benign.

## Phase 6 — Landing order, docs, and the definition of "full service"

Landing order to main, each as its own PR behind its gate:
Phase 0 fixes → Phase 1 upload → Phases 2+3 (surfaces, cursor)
→ Phase 4 (VBE core ops, one function per PR) → Phase 5.
Main keeps working drivers at every step; the integration branch
is deleted only after its content has landed or been explicitly
parked.

Docs to finish with the code: `docs/drivers/vbe.md` gains the
full op table and the honest envelope (drop "any VBE 2.0+ mode":
≤4096 wide, ≤32 MiB, 8/15/16/24/32bpp as implemented), VBEDIAG
listed as a client, BUILDING.md gains the host-test command,
and the support matrix records which features are
hardware-qualified vs host-tested vs prototype.

**"Full service" is defined as:** every VBE.JLM op in this plan
implemented in both engines where the hardware supports it,
negotiated by capability bits, pixel-proven on the DynaBook for
the hardware paths, host-tested for the software paths, and
consumed end-to-end by at least the gui-sdk or VBECTL. Anything
beyond that list is a new plan, not scope creep on this one.

---

## Decisions (ruled 2026-11-30 — the user's call: use the recommendations)

1. **ABI versioning: minor bumps.** Phases 2–4 ship as v1.1,
   v1.2, …; v1.0 clients keep working throughout. No v2.0 break
   is planned.
2. **Banked windows: LFB-only.** 4F05 gets the spec-correct
   failure in LFB mode; a real banked implementation is built
   only when a banked-mode consumer exists.
3. **Phase 4 API shape: private ops mapped to 4Fxx analogues.**
   New VBE.JLM ops in the existing ABI, documented against their
   4Fxx counterparts. No INT 10h interception.
4. **VBEBENCH lands with Phase 1.** The benchmark tooling is the
   qualification instrument for the upload work; it ships in
   cbprobe alongside VBECTL/VBEDIAG instead of being stranded on
   a side branch again.

## Sources

- VESA VBE Core Functions Standard 3.0 (1998) —
  https://pdos.csail.mit.edu/6.828/2012/readings/hardware/vbe3.pdf
- Linux tridentfb.c (xp_fill_rect / xp_copy_rect / accel_xp) and
  X.Org xf86-video-trident xp_accel.c / trident_regs.h —
  register and capability claims in Phase 5.
- ferric-gui-sdk docs/NEGOTIATED-VBE-UPLOAD.md and
  docs/FERRIC-ACCELERATION.md — the consumer contract.
- The 2026-11-30 VBE review (main @ 46572be) and the
  integration-branch review (@ ac56d99) — Phase 0 and the
  Phase 1/3 open items.

Follow-up (2026-11-30, post-Phase-1): a silicon-only defect the
phase gates could not see — Trident downward BitBlts issued
before the session's first FillRect left the destination
untouched and damaged rows below the rectangle, because
configure_mode left the OPER register without the 0x40 bit that
only fill_rect ever programmed and bit_blt never wrote OPER at
all. Found by the maintainer's eye during the step-4 Dillo run;
isolated with the VBESCRL/VBESCRL2 diagnostic clients (sections:
no-fill fails at 16bpp and 32bpp alike, fill-first is clean).
Fixed on this branch (configure programs oper|0x40, bit_blt
programs OPER before COMMAND, host regression test covers the
configure-then-blit history) and SILICON-PROVEN 2026-11-30:
against the gate-built fixed JLM (sha256 46e9ef82…), VBESCRL2
reports 0 mismatches in all six cases — the no-fill 16bpp and
32bpp sections that previously failed with 8064 / 431200
mismatches are pixel-clean (VS3RUN.LOG sha256 0167a59b…).
