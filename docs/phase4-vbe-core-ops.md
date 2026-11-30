# VBE core ops (ABI v1.3) — design

## Status and scope

Design, with its decisions recorded on 2026-11-30 (see the
Decisions section at the end); implementation lands on
`feat/vbe-core-ops`. Nothing here is advertised until the
qualification ladder in each section is climbed — in particular,
no capability bit makes a silicon claim before its register
route is proven in the live, MMIO-enabled state. Phase 4 of
PLAN.md layers the VBE 3.0 core functions that a
register-aware JLM can honestly provide onto the existing ABI, as
private ops mapped to their 4Fxx analogues (API shape ruled
2026-11-30: no INT 10h interception). Mode programming stays with
the VBIOS (4F02), as do mode tables (4F00/4F01); 4F0B, DDC/EDID,
stereo, and VBE/AI are out of scope per the charter and are not
re-litigated here.

The baseline is ABI v1.2 (`feat/vbe-phase2-3`): opcodes
0x00–0x13 allocated, status codes through
`VBE_ERR_NO_SURFACE_SPACE = 10`, capability bits through
`VBE_CAP_HW_CURSOR = 1 << 9`. This design adds twelve opcodes
(0x14–0x1F), five capability bits, **no new status codes**, and
one minor ABI bump for the whole phase. One function — 4F0A —
gets no opcode at all; the reasoning is in its section.

Two facts from the current code shape everything below:

- **Nothing in the provider touches display start, scanline
  length, palette, or power today.** There is no CRTC start-address
  write, no DAC code, no retrace polling (0x3DA is never read)
  anywhere in `crates/ferric-vbe`. Every drawing op addresses the
  LFB from offset 0 at `mode.pitch` — page-0 space — and the
  VBIOS mode set's display start of 0 is simply never changed.
- **The SDK present path has no flip.** `dos_fb_present` composes
  into a RAM shadow framebuffer and uploads damage rectangles into
  the visible page (op 7 or CPU copy), with scrolls served by
  BitBlt; `g_lfb_visible_bytes` covers exactly one page. The
  consumer for display start exists as a designed next step, not
  as a caller waiting on a symbol.

## ABI changes

`FERRIC_VBE_ABI_VERSION` moves from `0x0001_0002` to `0x0001_0003`
(v1.3) **once, when the first Phase 4 op lands** — not once per
op. PLAN.md lands Phase 4 one function per PR; per-op minor bumps
would make the version a changelog nobody can decode, and the
existing compat rule (same major, provider minor >= requested
minor) plus per-family cap bits already give clients exact
feature detection. Within the v1.3 minor, the cap bits — not the
version — are the per-feature truth: a mid-phase v1.3 provider
returns `VBE_ERR_UNSUPPORTED` for Phase 4 ops it has not landed
yet and keeps their cap bits clear, exactly as the dispatchers
already behave for unallocated opcodes.

New capability bits in `VbeCaps.caps_flags`, one per function
family (the Phase 2 precedent: a bit promises working ops, and a
distinction no client branches on is not minted):

- `VBE_CAP_DISPLAY_START = 1 << 10` — ops 0x14/0x15. A
  configuration-state bit like surfaces/cursor: set only while a
  mode is active **and** the provider has a silicon-proven
  register route for display start on the probed chip.
- `VBE_CAP_SCANLINE = 1 << 11` — ops 0x16/0x17, same gating. Set
  implies the adoption semantics of the 4F06 section are in
  force: a successful set *is* the mode's pitch.
- `VBE_CAP_DAC_FORMAT = 1 << 12` — ops 0x18/0x19. Same gating,
  plus a mode is active.
- `VBE_CAP_PALETTE = 1 << 13` — the palette-data set (op 0x1A).
  GetPaletteData (0x1B) is allocated in v1.3 but returns
  `VBE_ERR_UNSUPPORTED` (Decision 6); the bit promises the set,
  and a later minor that implements the get does so under this
  same bit. Same gating, plus a mode is active.
- `VBE_CAP_POWER = 1 << 14` — ops 0x1E/0x1F. Set only while a
  Trident is probed and the DPMS register route is proven; power
  is a controller function and does not require an active mode.

WindowControl (0x1C) and GetCurrentMode (0x1D) get **no cap bit**.
A deliberate, spec-mandated failure is not a capability, and a
state echo over data GetCaps already exposes is not one either;
clients detect both by the v1.3 version itself.

New opcodes, dispatched like the existing ops via the
`INT 2Fh AX=1684h BX=0xFD04` entry point, status in `EAX`/`AX`:

| Op | Name | 4Fxx analogue |
|---|---|---|
| `0x14` | SetDisplayStart | 4F07 BL=00/02/80/82 |
| `0x15` | GetDisplayStart | 4F07 BL=01 (+ 04 status) |
| `0x16` | SetScanlineLength | 4F06 BL=00/02 |
| `0x17` | GetScanlineLength | 4F06 BL=01/03 |
| `0x18` | SetDacFormat | 4F08 BL=00 |
| `0x19` | GetDacFormat | 4F08 BL=01 |
| `0x1A` | SetPaletteData | 4F09 BL=00/02/80 |
| `0x1B` | GetPaletteData | 4F09 BL=01/03 |
| `0x1C` | WindowControl | 4F05 (spec failure) |
| `0x1D` | GetCurrentMode | 4F03 |
| — | *(none)* | 4F0A — no analogue, see its section |
| `0x1E` | SetPowerState | 4F10 BL=01 |
| `0x1F` | GetPowerState | 4F10 BL=00/02 |

No new status codes. Every Phase 4 failure maps onto the existing
space, and the mapping deliberately mirrors the spec's AH codes
where the spec has an opinion:

- `VBE_ERR_NOT_CONFIGURED` (2) — no active mode (or, for power,
  no probed Trident), following the house pattern of the surface
  and cursor ops.
- `VBE_ERR_INVALID_MODE` (3) — the AH=03h analogue, "function
  invalid in the current video mode": WindowControl in an LFB
  mode, and SetDacFormat in a direct-colour mode. The spec
  prescribes AH=03h for exactly these two cases.
- `VBE_ERR_UNSUPPORTED` (6) — the AH=02h analogue, "not
  supported by the current hardware configuration": a scanline
  request beyond the hardware maximum, a defined power state the
  chip does not support, the secondary palette, and the palette
  get (allocated in v1.3, not implemented; the spec expressly
  permits the refusal).
- `VBE_ERR_INVALID_RECT` (4) — geometry and encoding violations:
  misaligned or frame-overflowing display start, palette ranges
  past 256 entries, unknown flag bits (the established
  reserved/flags precedent from ops 8 and 12) — and, in v1.3,
  the not-yet-defined `VBE_DS_SCHEDULED` bit, which is
  reserved-must-be-zero until the flip latch is proven
  (Decision 5).
- `VBE_ERR_HW_TIMEOUT` (7) — a retrace wait that expires; the
  operation makes no change, per the spec's rule for failed
  display-start requests. All Phase 4 ops also return it while
  the hardware fault latch is set, uniformly — unlike cursor
  release (Phase 3), no Phase 4 op is a recovery path, because
  ReleaseHw clears the latch and retires this state anyway.

## Register access: the shared unknown

Phase 4 needs four register groups the provider has never touched
in anger: CRTC start address (0x0C/0x0D plus Trident extension
bits), CRTC offset (0x13 plus extension bits), the DAC ports
(0x3C6–0x3C9), Input Status 0 (0x3DA, for retrace waits), and the
Trident DPMS control. The transport for those accesses is an
open hardware question, and this design does not presuppose its
answer. What silicon has established so far:

- Legacy-port CRTC access works in BIOS state (VBECURP,
  PLAN.md Phase 3): index selects and data reads/writes through
  0x3D4/0x3D5 are exact.
- The BAR1 MMIO mirror is **not** a transparent CRTC mirror on
  the 8820: index reads return FF, data reads return FF, and
  data written through the mirror read back garbled through the
  legacy ports (cursor registers 0x40–0x50). Any Phase 4 path
  that reads CRTC state through the mirror is void by that
  verdict.
- Enabling the GE sets CRTC 0x39 bit 0, and the engine code
  records that VGA PIO is blocked while that bit is set — i.e.
  in exactly the state a SetLfb-configured Trident mode lives
  in. Whether legacy-port CRTC/DAC access still lands in that
  state is what the pending Phase 3 cursor silicon package
  (VBECURQ) tests for the cursor register group; the
  VBECURP2 probe of the 0x38/0x39/0x3A readback pattern is
  staged in the same trip.

Design rule: all Phase 4 register access goes through one
provider-internal access layer per register group (the
`LegacyCursorRegs` pattern generalised — a trait over `VgaPio`
with a silicon-model test double), and **no Phase 4 op makes a
silicon claim until its register group's route is proven in the
live, MMIO-enabled state**. If legacy PIO proves blocked under
MMIO, the fallback is the MMIO-toggle bracket — sync the GE,
clear 0x39 bit 0 through the mirror (the `release_hw` path),
take the port access, re-enable — whose per-call cost is
acceptable for palette, scanline, and power, and questionable
for per-frame flips; in that world the scheduled-flip form may
have to wait for a mirror-write verdict for 0x0C/0x0D from the
VBECURP2 evidence. The cap bits above are how clients are told
which world they are in: a bit is set only for routes that are
proven, never for routes that are merely written.

Two chip questions are named here so the first implementation
PRs answer them before writing register code, from
xf86-video-trident's CRTC handling and a VBECURP-style probe:

1. Which Trident extension register carries start-address bits
   above bit 15 and offset bits above bit 7 on the 8820, and
   what is the start-address granularity (the spec's own
   protected-mode packing implies 4-byte units in packed modes;
   the op validates alignment against the *proven* granularity,
   designed as 4 bytes until the probe says otherwise)?
2. Is the 8820's DAC switchable between 6 and 8 bits per
   primary, and through which register? Until answered,
   GetDacFormat reports a fixed 6-bit DAC (see 4F08).

## 4F07 — Set/Get Display Start (ops 0x14, 0x15)

**Consumer.** The SDK present path, as its designed next step:
today `dos_fb_present` uploads damage into the displayed page,
so every present pays full upload cost for changed pixels and a
scroll is a BitBlt within that same page. With surfaces (Phase
2) a client can compose into an offscreen page-sized surface;
display start is the missing verb that makes presenting it a
register write instead of a copy — and the arena already
reserves the full firmware image-page set at ConfigureArena
time (`scanout_reserved = page_rounded * image_pages`), so the
pages a flip can legally display are already fenced off from
surface allocation. Game clients are the charter's other named
consumer (page flipping is the single highest-value missing VBE
function for games, per PLAN.md). The resident core's INT 33h
graphics mouse needs the *get* form if it ever composites
against a flipped display: it must know which page is on screen
before touching it.

**Spec semantics** (VBE 3.0, Function 07h). BL=00h sets the
display start from (CX, DX) = (first displayed pixel, first
displayed scan line); BL=01h gets it; BL=80h is BL=00h performed
during vertical retrace. VBE 3.0 adds BL=02h, which takes the
start address directly as a byte offset in ECX, *schedules* it
to take effect at the next vertical retrace, and returns
immediately; BL=82h schedules and then waits until the address
has changed; BL=04h reports whether a scheduled flip has
occurred (CX != 0 once it has). The spec prefers the byte form:
the (x, y) form "has problems in 24bpp modes" because some
(x, y) pairs do not map to a representable address. If the
requested start does not leave a full page of video memory, or
is otherwise unavailable, "the Function call should fail and no
changes should be made." The stereoscopic subfunctions
(03/05/06/83) are out of scope per the charter; the spec itself
directs implementations without stereo hardware to fail them.

**Design.** One canonical input form: the byte offset (the
02/82 form). The (x, y) form is not offered — a client computes
`offset = y * pitch + x * bytes_per_pixel` against the pitch it
already holds, and the provider is spared a second, lossy
encoding of the same state. Scheduling is flags, not
subfunctions:

```rust
/// SetDisplayStart request (op 0x14).
#[repr(C)]
pub struct VbeSetDisplayStartReq {
    /// Display start as a byte offset into the LFB.
    pub offset: u32,
    /// Scheduling flags (VBE_DS_*). 0 = immediate (BL=00h form).
    pub flags: u32,
    /// Must be 0 in v1.3.
    pub reserved: u32,
} // SIZE = 12

pub const VBE_DS_SCHEDULED: u32 = 1 << 0; // BL=02h: latch at next retrace.
/// RESERVED in v1.3, must be 0 (Decision 5, see Scheduling honesty).
pub const VBE_DS_WAIT: u32 = 1 << 1;      // BL=80h/82h: return after retrace/flip

/// GetDisplayStart request (op 0x15); the driver fills all fields.
#[repr(C)]
pub struct VbeGetDisplayStartReq {
    /// Out: the display start currently in effect (byte offset).
    pub offset: u32,
    /// Out: the scheduled start, valid while `flip_pending` != 0.
    pub pending_offset: u32,
    /// Out: nonzero while a scheduled flip has not yet occurred
    /// (the BL=04h status).
    pub flip_pending: u32,
    /// Must be 0 in v1.3.
    pub reserved: u32,
} // SIZE = 16
```

Validation, all before any register write: a mode is active
(`NOT_CONFIGURED` otherwise); `offset` is aligned to the proven
start granularity; `offset + pitch * height` fits inside the
mapped LFB size with checked arithmetic (`INVALID_RECT`
otherwise — the spec's full-page rule, evaluated at the
*logical* pitch if 4F06 has changed it). The flip target is
deliberately **not** restricted to the reserved scanout pages:
a page-sized surface's offset is a legal flip target, which is
what makes zero-copy present possible. In exchange, the
semantics of the existing drawing ops are stated plainly and do
not move: **FillRect, BitBlt, Upload, and BlitSurface address
offset-0 page space, always** — BlitSurface presents to page 0
whether or not page 0 is currently displayed. Display start is
independent CRTC state; a client flips *or* blits, and mixing
the two present models in one session is the client's
responsibility.

The get form returns driver-tracked state, never a CRTC
readback: the mirror cannot read CRTC state on this chip
(Phase 3 verdict), and legacy readback in the live state is the
unproven route above. Tracked state is exact for every start
set through this op and is reset by the lifecycle events below;
a start programmed behind the provider's back (a client's own
INT 10h 4F07) is invisible to it — the same documented caveat
4F03 carries.

Scheduling honesty: on a standard CRTC, start-address writes
latch at the next frame boundary, which would make SCHEDULED
the natural implementation and IMMEDIATE the approximation.
Whether the 8820 latches or shows a mid-frame tear is a silicon
property, not a spec one. In v1.3 the SCHEDULED bit is
reserved-must-be-zero (Decision 5): a request with it set is a
flags violation and fails with `VBE_ERR_INVALID_RECT`, and the
immediate form is the only form. Until a probe proves
latch-at-retrace, no flip can be pending, so `pending_offset`
reads 0 and `flip_pending` reads 0; when the latch is proven, a
later minor defines the bit's semantics without renumbering.
WAIT is implemented by polling Input Status 0 (0x3DA bit 3)
with a bounded spin and returns `VBE_ERR_HW_TIMEOUT`, changing
nothing, if retrace never comes.

**Interactions.** A successful SetLfb resets the tracked start
to 0 and clears any pending flip (the VBIOS mode set does the
same to the hardware). ReleaseHw and detach retire the tracked
state with the mode. ConfigureArena does not interact: the
arena fences allocation, not display. The hardware cursor is
screen-positioned and unaffected by flips — it stays where it
was put while the image moves under it, which is the hardware's
own behaviour and the correct one. Before programming the
registers the implementation syncs the GE (op 5 semantics) if
it is hardware-ready, so a flip never races an in-flight blit.

**Qualification.** Host: the validation matrix (alignment,
frame-fits at both pitches, flag encodings), tracked-state get,
pending/status transitions against a mock register/retrace
model in the `SiliconPio` style, reset on SetLfb/ReleaseHw,
failed-SetLfb preservation. QEMU: the degrade path only (no
Trident, cap bit clear, ops refuse cleanly) — the VBECURQ
precedent. Silicon: a VBESTART client in the fixed-adapter
package — render two full pages with distinct patterns, flip
between them, and audit the CRTC start registers back through
legacy ports; the flip itself is proven visually (an LFB
readback cannot see a display-start change — the memory does
not move), with a scheduled-flip leg that swaps patterns
mid-frame and checks for the absence of a torn frame. Hardware
pass is claimed only on that collected evidence.

## 4F06 — Set/Get Logical Scan Line Length (ops 0x16, 0x17)

**Consumer.** The same present-path and game clients as 4F07:
a logical scanline wider than the display is the prerequisite
for virtual-screen panning (set a wide pitch, then move the
display start within it) and for page layouts that do not pack
pages back-to-back at the visible pitch. Nobody in-tree calls
it today — the SDK's mode finder takes the firmware pitch as
given — so, as with surfaces, this lands as driver capability
plus harness proof, not as a consumer integration.

**Spec semantics** (Function 06h). BL=00h sets the length in
pixels (CX), BL=02h in bytes; BL=01h gets it; BL=03h gets the
maximum. The hardware may not achieve the requested value: "the
next larger value will be selected that will accommodate the
desired number of pixels or bytes, and the actual number of
pixels will be returned in CX." Every form returns BX = bytes
per scan line, CX = actual pixels per scan line, DX = maximum
number of scan lines at that length given usable memory. A
request beyond the hardware's capability fails with AH=02h.
(The spec also notes the get subfunction is unsupported via the
BIOS protected-mode table — one of several gets that table
omits; see 4F0A for why that pattern matters and why it does
not bind this ABI, whose gets are first-class ops.)

**Design.** Set and get are separate ops, and the set writes
the spec's return values back through the request block (the
CreateSurface handle precedent):

```rust
/// SetScanlineLength request (op 0x16).
#[repr(C)]
pub struct VbeSetScanlineReq {
    /// In: desired length, in pixels (or bytes if VBE_SL_BYTES).
    pub requested: u32,
    /// In: flags. Bit 0 (VBE_SL_BYTES): `requested` is in bytes.
    pub flags: u32,
    /// Out: actual bytes per scan line selected.
    pub actual_bytes: u32,
    /// Out: actual pixels per scan line selected.
    pub actual_pixels: u32,
} // SIZE = 16

pub const VBE_SL_BYTES: u32 = 1 << 0;

/// GetScanlineLength request (op 0x17); the driver fills all fields.
#[repr(C)]
pub struct VbeGetScanlineReq {
    /// Out: current bytes per scan line.
    pub bytes_per_scanline: u32,
    /// Out: current pixels per scan line.
    pub pixels_per_scanline: u32,
    /// Out: maximum bytes per scan line (the BL=03h form).
    pub max_bytes: u32,
    /// Out: maximum pixels per scan line.
    pub max_pixels: u32,
    /// Out: maximum scan lines at the current length.
    pub max_lines: u32,
} // SIZE = 20
```

The central decision: **a successful set adopts the new pitch
as the mode's pitch.** The alternative — programming the CRTC
offset register and leaving `mode.pitch` alone — decouples the
hardware stride from the stride every drawing op, the arena
allocator, and the GE's pitch registers use, and the first
FillRect after such a set would paint a diagonal tear across
the screen while reporting success. So a set is a mode-state
change with SetLfb-grade semantics:

- Validation is SetLfb's: the selected pitch must be >=
  width * bytes_per_pixel, computed with checked arithmetic;
  the Phase 0 stride-wrap precondition applies to the GE
  encoding — a pitch the GE cannot encode degrades the mode to
  the software engine, exactly as SetLfb handles such modes,
  rather than failing the set.
- Rounding follows the spec: the selected value is the
  smallest representable pitch that accommodates the request
  (CRTC granularity rounds up), and the actuals are written
  back. A request the hardware cannot represent at all returns
  `VBE_ERR_UNSUPPORTED` (the AH=02h analogue); zero returns
  `VBE_ERR_INVALID_RECT`.
- On success the implementation programs the CRTC offset (and
  its extension bits), reprograms the GE pitch registers from
  the new pitch, updates `mode.pitch`, resets the display
  start to 0 (the old start's arithmetic was in the old
  pitch), and **invalidates the arena and the cursor session**
  — surfaces are pitch-matched allocations and the scanout
  page size has changed, so ConfigureArena must be re-run,
  exactly as after a SetLfb. A failed set changes nothing,
  surfaces included.

**Interactions.** SetLfb resets the pitch to the descriptor's,
discarding any virtual pitch with the mode. GetScanlineLength
reads tracked state (`mode.pitch` and the mode geometry), so
it is exact by construction. Display start validation uses the
logical pitch from the moment a set succeeds. The cursor
session dies with the arena invalidation, registers restored
first, per the established teardown order.

**Qualification.** Host: adoption semantics (pitch adoption,
arena/cursor invalidation, display-start reset, failed-set
preservation), the rounding rule, maximum computation against
the mapped size, GE-encodability degradation. QEMU: degrade
path only. Silicon: a VBESCAN client — widen the pitch, prove
drawing honours it (FillRect pattern read back at the *new*
stride — readback works here because drawing, not just
display, uses the pitch), then pan within the virtual screen
via op 0x14 with a visual check.

## 4F08/4F09 — DAC palette format and palette data (ops 0x18–0x1B)

**Consumer.** Any 8bpp consumer — and, today, none in-tree: the
SDK's mode finder accepts only 16bpp modes, and the provider
has no palette code at all. The honest consumer statement is
the charter's: palette services are needed by 8bpp game
clients (palette fades are the era's standard transition
effect, and the spec's own 4F09 notes call out exactly that
use) and by any future 8bpp SDK mode. This family lands as
capability plus harness proof. In direct-colour modes the DAC
is bypassed for display, and the spec's failure rule below is
part of the contract, not an edge case.

**Spec semantics** (Functions 08h, 09h). 4F08 BL=00h sets the
DAC width in bits per primary (BH); if the hardware cannot
select the requested width, "the next lower value that the
hardware is capable of will be selected" and the resulting
width is returned; BL=01h gets it. The width "is assumed to be
reset to the standard VGA value of 6 bits per primary color
during any mode set." 4F08 "will return failure code AH=03h if
called in a direct color or YUV mode." 4F09 loads palette data
from an array of 4-byte entries — **Blue, Green, Red, alignment**
— with BL=00h set / 01h get, 02h/03h the secondary palette
(which returns AH=02h where no secondary palette exists), and
80h the set-during-retrace variant for fades. Two 3.0
relaxations matter: get-palette (01/03) is "no longer mandatory
for VBE 3.0, and may return a failure code if called," and
4F09 as a whole is optional on fully VGA-compatible controllers
(Appendix 1), whose applications can program the DAC ports
directly. Values pass through at the current DAC width: in
6-bit mode the six bits are LSB-justified, and the application
programs full bytes regardless.

**Design.** Four ops, set/get split as elsewhere. Palette data
travels as an inline payload on the set (the op 7 transport,
whose rules it inherits). The get half of the palette pair is
allocated but not implemented in v1.3 (Decision 6): op 0x1B
returns `VBE_ERR_UNSUPPORTED` in every state — the refusal VBE
3.0 expressly permits for this function — and a later minor can
implement it under the same opcode once the DAC readback route
is proven on silicon. GetDacFormat *is* implemented: the width
is provider-tracked state (reset to 6 at every mode set, per
the spec), so the get is an exact state echo and needs no DAC
readback.

```rust
/// SetDacFormat request (op 0x18).
#[repr(C)]
pub struct VbeSetDacFormatReq {
    /// In: desired bits per primary colour.
    pub desired_bits: u32,
    /// Out: actual bits per primary colour selected.
    pub actual_bits: u32,
} // SIZE = 8

/// GetDacFormat request (op 0x19); the driver fills all fields.
#[repr(C)]
pub struct VbeGetDacFormatReq {
    /// Out: current bits per primary colour.
    pub actual_bits: u32,
    /// Out: nonzero if the DAC width can be switched.
    pub switchable: u32,
} // SIZE = 8

/// SetPaletteData request (op 0x1A): fixed header followed
/// immediately by `count` 4-byte entries in spec order
/// (Blue, Green, Red, alignment).
#[repr(C)]
pub struct VbeSetPaletteDataReq {
    /// First palette register to update.
    pub first: u16,
    /// Number of palette registers to update (1..=256).
    pub count: u16,
    /// Flags: bit 0 secondary palette, bit 1 wait for retrace.
    pub flags: u32,
    /// Payload size in bytes; must equal `count * 4`.
    pub payload_bytes: u32,
    /// Must be 0 in v1.3.
    pub reserved: u32,
} // SIZE = 16

pub const VBE_PAL_SECONDARY: u32 = 1 << 0;
pub const VBE_PAL_WAIT_RETRACE: u32 = 1 << 1;

/// GetPaletteData request (op 0x1B): fixed header; once
/// implemented, the driver writes `count` 4-byte entries into
/// the block after it. In v1.3 the op returns
/// `VBE_ERR_UNSUPPORTED` and writes nothing (Decision 6).
#[repr(C)]
pub struct VbeGetPaletteDataReq {
    pub first: u16,
    pub count: u16,
    /// Flags: bit 0 secondary palette.
    pub flags: u32,
} // SIZE = 8
```

Rules: `first + count <= 256` and `payload_bytes == count * 4`
else `INVALID_RECT`; the payload ceiling is 1 KiB, far under
`VBE_UPLOAD_MAX_BYTES`, so the transport needs no change. The
secondary palette does not exist on this hardware: any request
with `VBE_PAL_SECONDARY` returns `VBE_ERR_UNSUPPORTED`, the
AH=02h analogue the spec prescribes. SetDacFormat in a mode
with bpp > 8 returns `VBE_ERR_INVALID_MODE` (the spec's AH=03h
rule); in a palette mode it selects the next lower achievable
width and writes it back with `VBE_OK` — requesting 8 from a
6-bit DAC is a successful set of 6, not a failure. The tracked
DAC width resets to 6 on every successful SetLfb. Palette
values are passed to the DAC unscaled, per the spec. The
retrace-wait flag polls 0x3DA with the same bounded spin and
no-change-on-timeout rule as display start.

**Interactions.** Palette state is mode-adjacent, not mode
state: SetLfb resets only the tracked *width* (the VBIOS mode
set resets the hardware); palette *contents* are the client's
— the provider neither saves nor restores them across SetLfb,
ReleaseHw, or the cursor lifecycle (the hardware cursor's two
colours are stored as CRTC RGB, not palette indices, and are
unaffected by palette writes in any mode). The GE never reads
the DAC; no sync is required. In 8bpp modes the surface and
upload paths are indifferent to palette contents — they move
indices; the palette decides what the indices mean.

**Qualification.** Host: range/payload accounting, the
secondary-palette refusal, the direct-colour failure, the
next-lower selection rule against a model DAC, width reset on
SetLfb. QEMU: degrade path. Silicon: a VBEPAL client — set an
8bpp mode through the normal path, load a distinctive palette,
fill the screen with chosen indices and confirm visually; read
the DAC back through 0x3C7/0x3C9 in the probe to prove the get
route — the evidence a later minor needs before it may
implement GetPaletteData, which returns `UNSUPPORTED`
throughout v1.3 (Decision 6); a retrace-synced fade sequence
as the final visual leg.

## 4F05 — Display Window Control (op 0x1C)

**What the provider does today.** Nothing — and that is the
finding. There is no window op: both asm dispatchers answer any
unallocated opcode, a window request included, with
`VBE_ERR_UNSUPPORTED` (6). The SDK's only window caller,
`vbe_set_bank`, runs on its non-LFB fallback path and calls the
**VBIOS** through INT 10h — it never reaches the JLM, and in
LFB modes the SDK never calls it at all. So no existing client
is broken by the current behaviour; the question is purely
which failure a v1.3 provider should give a client that asks
*it* for a window.

**Spec semantics** (Function 05h), and they are unusually
direct. Application Developer's Note: "This function is not
intended for use in a linear frame buffer mode, if this
function is requested, the function call will fail with the
VBE Completion code AH=03h." VBE BIOS Implementation Note:
"If this function is called while in a linear frame buffer
memory model, this function **must** fail with completion code
AH=03h." The charter's ruling matches: LFB-only, "implement
the correct failure now."

**Design.** Work *is* needed, but it is twenty lines: allocate
the op so the failure is the spec's, not the dispatcher's
default. `VBE_ERR_UNSUPPORTED` tells a spec-written client
"this provider has no window function"; AH=03h tells it
"windows are invalid in this mode" — the answer it branches
on, and the only correct one from a provider whose every mode
is an LFB mode.

```rust
/// WindowControl request (op 0x1C): the 4F05 analogue. In an
/// LFB mode every form fails with VBE_ERR_INVALID_MODE, per
/// the spec's AH=03h rule; the layout exists so the op is a
/// real analogue if a banked-mode consumer ever appears.
#[repr(C)]
pub struct VbeWindowReq {
    /// Window number: 0 = Window A, 1 = Window B.
    pub window: u32,
    /// In (set): window position in granularity units.
    /// Out (get): current position — never written in v1.3.
    pub position: u32,
    /// Flags: bit 0 = get instead of set.
    pub flags: u32,
} // SIZE = 12

pub const VBE_WIN_GET: u32 = 1 << 0;
```

Behaviour: no active mode → `VBE_ERR_NOT_CONFIGURED` (house
pattern); active LFB mode → `VBE_ERR_INVALID_MODE` for both
set and get, with no state read or written. Banked support is
not designed, stubbed, or promised: it arrives, if ever, only
with a banked-mode consumer (ruling of 2026-11-30), at which
point this layout carries it without an ABI change.

**Qualification.** Host: both codes in both states. QEMU and
silicon: a two-line assertion in the VBESTART/VBEQ packages —
the op returns 3 after SetLfb — riding along, never a package
of its own.

## 4F03 — Return Current Mode (op 0x1D)

**Consumer.** Bookkeeping clients: a client that shares the
display across components (the resident core handing the
screen to a game and back is the shape) needs to ask "what
mode is live" without having witnessed the SetLfb. GetCaps
already returns the mode's geometry; what it does not return
is the mode *number* — the one datum 4F03 exists for.

**Spec semantics** (Function 03h). Returns BX = current mode:
bits 0–13 the mode number, bit 14 set for the linear/flat
framebuffer model, bit 15 set if memory was not cleared at the
last mode set. And the spec's own honesty clause: "This
function is not guaranteed to return an accurate mode value if
the mode set was not done with VBE Function 02h."

**Design.** The op reports the SetLfb-registered mode, exactly
as the charter prescribes ("implement as SetLfb-registered
mode reporting, documented as such"):

```rust
/// GetCurrentMode request (op 0x1D); the driver fills `mode`.
#[repr(C)]
pub struct VbeGetCurrentModeReq {
    /// Out: mode number as registered by SetLfb (bits 0..13),
    /// with bit 14 set (LFB model) and bit 15 set (the provider
    /// does not clear display memory at SetLfb).
    pub mode: u32,
    /// Must be 0 in v1.3.
    pub reserved: u32,
} // SIZE = 8
```

The number is `VbeModeDesc.mode_num` verbatim in the low 14
bits — the field is documented "informational" in v1.0, and
this op is what makes it contractual: a client that registers
a meaningless number gets it back, which is the correct
incentive. Bit 14 is always set (every provider mode is an
LFB mode). Bit 15 is always set: SetLfb never clears display
memory, and claiming the VBIOS's clear (which the provider
did not witness and cannot verify) would be exactly the kind
of overclaim the spec's caveat warns about. Before any
successful SetLfb, and after ReleaseHw or detach retire the
registration, the op returns `VBE_ERR_NOT_CONFIGURED`.

**Interactions.** None beyond the lifecycle: the registration
is `st.mode` itself, so failed SetLfb preserves the previous
answer and a successful one replaces it, in lockstep with
GetCaps.

**Qualification.** Host: the three states (unconfigured,
registered, retired) and the flag bits. QEMU/silicon: asserted
in the same ride-along legs as WindowControl.

## 4F0A — Protected Mode Interface: no analogue

**What the spec function is.** Function 0Ah returns a pointer
to a table containing *relocatable 32-bit code* — entry points
for set-window, set-display-start, and set-palette — plus a
ports-and-memory subtable, which the application copies into
its own memory and calls directly, bypassing INT 10h. It is,
in other words, a mechanism for handing protected-mode clients
callable BIOS code. The core spec already demotes it: "For VBE
3.0 and above this function is optional," because the 3.0
protected-mode entry point supersedes it. The charter's
version of the idea was to repackage this provider's hot
functions "into the standard table format" for generic
clients.

**Why no op.** The deliverable does not survive contact with
what this provider is:

1. **The JLM already is the protected-mode interface.** Its
   PM32 dispatch entry (INT 2Fh AX=1684h, DDB 0xFD04) is how
   every existing client calls every op, at full speed, with
   status returns the 4F0A code fragments explicitly do *not*
   provide ("the 32-bit version returns no Return Status
   information"). A 4F0A-shaped table would be a second,
   strictly worse dispatch format for the same functions.
2. **The code-blob contract is a BIOS ROM's contract, not a
   JLM's.** The table's code must be position-independent,
   callable under client-built selectors, and stable across
   the client's lifetime. VBE.JLM code is ring-0 module code
   with Jemm-managed mappings; handing clients offsets into it
   to copy and execute would export the module's internals as
   ABI — the opposite of the dispatch boundary every phase so
   far has kept.
3. **There is no generic-table consumer.** The clients that
   exist (SDK, resident core, the cbprobe harness family) all
   speak the DDB dispatch. A generic VBE client that expects a
   real 4F0A table expects it from a VBIOS behind INT 10h,
   which the charter has ruled out of scope (no INT 10h
   interception) — a JLM-side table would be discoverable by
   nobody.
4. **The useful residue is documentation, and it already
   exists.** What a porter actually needs from 4F0A is the
   knowledge of which PM entry serves which function. That is
   the op table at the top of this document: every function
   the 4F0A table would carry (05, 07, 09) has a named op here.

Disposition: no opcode, no table, no stub. If a concrete
consumer that can only speak the 4F0A format ever appears, the
question reopens with that consumer named — the same rule the
charter applies to banked windows. This section is the
documentation the charter's item 6 asked the design phase to
produce.

## 4F10 — VBE/PM power states (ops 0x1E, 0x1F)

**Consumer.** The resident core's power/idle path: the core
already owns platform power on the DynaBook (APM 1.2 in its
gate history, the PMU verbs in FERRIC.JLM), and display
blanking is the missing display-side counterpart — an idle
timeout that can drop the panel to standby or off without a
mode change, on a laptop whose backlight is a real battery
cost. No in-tree caller exists today; the qualification tenant
is a cbprobe client with a human at the panel.

**Spec semantics** (VBE/PM, reached as Function 10h). BL=00h
reports capabilities: BH = supported-state bitmask (bit 0
standby, bit 1 suspend, bit 2 off, bit 3 reduced-on), BL =
VBE/PM version (major in the high nibble). BL=01h sets the
power state from BH: 00h on, 01h standby, 02h suspend, 04h
off, 08h reduced-on (the flat-panel state). BL=02h gets the
current state in BH. The states are DPMS signalling states:
standby/suspend/off progressively drop the sync signals and,
on a flat panel, the backlight with them.

**Design.** The capabilities report folds into the get op (the
supported mask is a static property of the chip route, and a
third op to fetch it would be bookkeeping about bookkeeping):

```rust
/// SetPowerState request (op 0x1E).
#[repr(C)]
pub struct VbeSetPowerStateReq {
    /// Power state, spec encoding: 0=on, 1=standby, 2=suspend,
    /// 4=off, 8=reduced-on.
    pub state: u32,
    /// Must be 0 in v1.3.
    pub reserved: u32,
} // SIZE = 8

/// GetPowerState request (op 0x1F); the driver fills all fields.
#[repr(C)]
pub struct VbeGetPowerStateReq {
    /// Out: supported-state bitmask (the BL=00h BH report).
    pub supported_mask: u32,
    /// Out: current power state, spec encoding.
    pub current_state: u32,
    /// Out: VBE/PM version (0x10 = 1.0).
    pub pm_version: u32,
} // SIZE = 12
```

An undefined state value returns `INVALID_RECT`; a defined
state outside the supported mask returns `UNSUPPORTED` (the
AH=02h pattern). The tracked state resets to ON on a
successful SetLfb, ReleaseHw, and detach — a VBIOS mode set
restores the syncs, and ReleaseHw hands the display back to
the BIOS in the on state; claiming otherwise in the get would
be a state echo of something the provider no longer controls.
Drawing ops are unaffected by power state: they write VRAM
whether or not the panel is lit, and a return to ON must find
mode, display start, and palette exactly as they were — the
implementation may touch only the DPMS control path, and any
register it shares with the mode state is saved and restored.
Power ops do not require an active mode (a Trident probed is
enough — blanking a text-mode screen from the core's idle path
is a real use), and are the one Phase 4 family gated on the
chip rather than the mode, which is why their `NOT_CONFIGURED`
condition is "no Trident probed."

The register route itself — which Trident control carries
DPMS sync signalling on the 8820, and whether the panel
backlight follows it on the DynaBook's LCD — is unproven, and
the doc does not invent it: the first implementation PR takes
it from xf86-video-trident's DPMS handling and a probe, and
`VBE_CAP_POWER` stays clear until the silicon leg below
passes. The supported mask is whatever that leg proves, state
by state — an unproven state is an unsupported state.

**Qualification.** Host: state-encoding validation, the
supported-mask refusal, tracked-state resets. QEMU: degrade
path (no Trident → `NOT_CONFIGURED`, bit clear). Silicon: a
VBEPM leg through the fixed adapter with the owner at the
panel — set OFF (panel visibly blanks), set ON (the same
frame returns, proving state preservation), then each
supported state in turn; this leg follows the coordinator's
stop conditions and is never run unattended, since a failure
mode of the test is a dark screen.

## Compatibility

v1.0–v1.2 clients are unaffected: opcodes 0x00–0x13, their
layouts, and the caps structure do not change; bits 10–14
appear in a flags field clients already treat as a mask, and
the minor bump passes the existing compat check. The new
status-code *meanings* are confined to opcodes 0x14–0x1F, which
older clients never issue. A v1.3 client on a v1.2 provider
sees the version at 1.2 and the bits clear, and falls back
exactly as surface clients do on a v1.0 provider. Clients that
issue Phase 4 ops must check the family's cap bit (or, for
0x1C/0x1D, the version) first — a mid-phase v1.3 provider
answers unlanded ops with `VBE_ERR_UNSUPPORTED`, and that
answer must never be mistaken for a landed op's verdict (in
particular, it is not WindowControl's spec failure, which is
`VBE_ERR_INVALID_MODE`).

## Qualification plan (summary)

Per-op detail is in each section; the shape is uniform and
follows the Phase 2/3 ladder. Host tests first, against
silicon-model register doubles, with the validation and
lifecycle matrices as the entry fee. QEMU proves only the
degrade paths (QEMU has no Trident; that limitation is stated
in every smoke, never smoothed over). Silicon runs through the
dynabook-agentd coordinator as fixed-adapter packages with
pinned hashes and collected evidence — VBESTART/VBESCAN and
VBEPAL as new harness clients, WindowControl and
GetCurrentMode as ride-along assertions, VBEPM as an attended
leg. No hardware claim is made for any cap bit before its
silicon leg passes. Landing order is the charter's: one
function per PR, in the priority order of the op table —
4F07 first, 4F10 last — behind the v1.3 bump taken by the
first PR.

## Decisions (ruled 2026-11-30 — Decision: use the recommendations)

The design's open questions were ruled on 2026-11-30: all
eight recommendations were adopted. The body above is written
to these decisions; where a decision refines the draft
recommendation it displaces, the refinement is recorded in
the item.

1. **One ABI bump for the phase.** v1.3 is taken once, by the
   first Phase 4 implementation, with cap bits as the
   per-feature truth for the rest of the phase. Per-op bumps
   multiply client version checks without adding information
   the bits do not already carry.
2. **Per-family capability bits.** Display start `1 << 10`,
   scanline `1 << 11`, DAC format `1 << 12`, palette `1 << 13`,
   power `1 << 14`. Real configurations split the families —
   display start can be proven while the DAC read route is
   not — and one umbrella bit would either overpromise the
   unproven families or hold back the proven ones.
   Refinement of the draft: DAC format and palette data are
   separate families with separate bits (the draft grouped
   them under one "palette services" bit), so the palette bit
   promises the palette-data set on its own. WindowControl
   and GetCurrentMode get no bit.
3. **Display start input form: byte offset only** (the spec's
   preferred 02/82 form). The (x, y) form is lossy in 24bpp
   by the spec's own account, and every client that knows its
   pitch — all of ours — can compute the offset.
4. **Scanline adoption.** A successful SetScanlineLength
   adopts the selected pitch as `mode.pitch`, with full
   SetLfb-grade semantics (GE reprogram, arena and cursor
   invalidation, display-start reset). A CRTC-only set is not
   implemented: it would leave every drawing op addressing
   memory at a stride the hardware is no longer using.
5. **Scheduled flip: proof first — and in v1.3 the flag is
   reserved-must-be-zero.** Only the immediate form is
   implemented; a request with `VBE_DS_SCHEDULED` set fails
   with `VBE_ERR_INVALID_RECT`. Refinement of the draft: the
   draft had the unproven flag return `UNSUPPORTED`; as a
   reserved bit it is a flags violation under the ops 8/12
   precedent, and the reserved reading is the one
   implemented. This is the standing evidence rule applied
   to a timing property instead of a register.
6. **Palette is set-only in v1.3.** SetPaletteData is
   implemented; GetPaletteData is allocated but returns
   `VBE_ERR_UNSUPPORTED` unconditionally. Refinement of the
   draft: the draft would have let the silicon DAC-readback
   leg decide the get's behaviour within v1.3; the decision
   fixes the refusal for the whole v1.3 minor, and the
   readback evidence gates a later minor instead.
7. **4F0A: no analogue.** No opcode, no table, no stub. The
   subtable without the code serves no caller the code would
   not also be needed by, and the mapping documentation in
   the 4F0A section carries the portable value.
8. **WindowControl spends its opcode.** Op 0x1C returns
   `VBE_ERR_INVALID_MODE` deliberately in an LFB mode, per
   the charter's "implement the correct failure now" — the
   spec distinguishes AH=03h from a missing function, and
   clients written against the spec branch on that
   distinction.
