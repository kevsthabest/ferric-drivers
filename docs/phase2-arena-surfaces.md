# Arena-backed offscreen surfaces (ABI v1.1) — design

## Status and scope

Design only; nothing in this document is implemented or advertised
yet. Phase 2 of PLAN.md wires the existing `VramArena` and its
cached-blit path to the JLM dispatcher: today the arena is compiled,
host-tested, and unreachable — no opcode allocates, destroys, or
blits an offscreen surface. This design adds four ops, one
capability bit, two status codes, and a minor ABI bump. It
deliberately does not extend the VRAM mapping, probe VRAM, or
change any v1.0 behaviour.

The eight questions this design originally left open were ruled on
2026-11-30; the rulings are recorded under "Decisions" at the end
of this document and folded into the body where they change it.

Dillo/SDK adoption is an explicit non-goal. The SDK compositor
currently peaks at 0 bytes of offscreen use in Dillo browsing, so
there is no live consumer waiting; the qualification tenant is the
FLTK14 image-surface harness. This phase lands the driver capability
plus harness proof only, per the PLAN.md Phase 2 note: do not build
consumers for surfaces nothing allocates.

## ABI changes

`FERRIC_VBE_ABI_VERSION` moves from `0x0001_0000` to `0x0001_0001`
(v1.1). The existing version-compat rule (same major, provider minor
>= requested minor) means v1.1 providers serve v1.0 clients
unchanged, and v1.1 clients can detect a v1.0 provider by version
and by the absent capability bit.

New capability bit in `VbeCaps.caps_flags`:

- `VBE_CAP_SURFACES = 1 << 8` — provider accepts the surface ops
  below against a configured arena. Bit 8 was previously always
  zero; v1.0 clients already mask the flags word, so its appearance
  is invisible to them. One bit covers all four surface ops; there
  is no separate hardware/software split (decision 2). The bit is
  advertised whenever the surface ops are functionally correct,
  including when they are served entirely by the software path —
  the bit promises working ops, not a hardware engine; wherever
  the hardware path does serve a blit, its result must be
  pixel-identical to the software result (decision 8).

New opcodes, dispatched like the existing ops via the
`INT 2Fh AX=1684h BX=0xFD04` entry point, status in `EAX`/`AX` as
usual:

- `AX = 0x0008`: CreateSurface (`ES:DI` in V86, flat `EDI` in PM32
  -> `VbeCreateSurfaceReq`)
- `AX = 0x0009`: DestroySurface (-> `VbeDestroySurfaceReq`)
- `AX = 0x000A`: BlitSurface (-> `VbeBlitSurfaceReq`)
- `AX = 0x000B`: UploadSurface (-> `VbeUploadSurfaceReq`)

Two new status codes, returned only by the surface ops:

- `VBE_ERR_STALE_HANDLE = 9` — the handle does not name a live
  surface (destroyed, never issued, wrong serial, or invalidated).
- `VBE_ERR_NO_SURFACE_SPACE = 10` — the surface table is full or no
  free arena range fits the request.

Request layouts follow the existing `#[repr(C)]` style (fixed size,
4-byte alignment, reserved fields must be zero):

```rust
/// CreateSurface request; on success the driver fills `handle`.
#[repr(C)]
pub struct VbeCreateSurfaceReq {
    pub width: u16,
    pub height: u16,
    /// Must be 0 in v1.1.
    pub flags: u32,
    /// Out: opaque surface handle (arena slot + serial). 0 on failure.
    pub handle: u64,
} // SIZE = 16

/// DestroySurface request.
#[repr(C)]
pub struct VbeDestroySurfaceReq {
    pub handle: u64,
} // SIZE = 8

/// BlitSurface request: surface rectangle to visible-surface rectangle.
#[repr(C)]
pub struct VbeBlitSurfaceReq {
    pub handle: u64,
    pub src_x: u16,
    pub src_y: u16,
    pub dst_x: u16,
    pub dst_y: u16,
    pub w: u16,
    pub h: u16,
    /// Raster operation (0 or `VBE_ROP_SRCCOPY` in v1.1).
    pub rop: u32,
} // SIZE = 24

/// UploadSurface request: fixed header followed immediately by
/// native-format, tightly packed pixels, exactly like op 7.
/// `x`/`y` address the destination rectangle inside the surface.
#[repr(C)]
pub struct VbeUploadSurfaceReq {
    pub handle: u64,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub payload_bytes: u32,
    /// Must be 0 in v1.1.
    pub reserved: u32,
} // SIZE = 24
```

Handles cross the ABI as the arena's existing (slot, serial) pair
packed into the opaque `u64`. The serial is the stale-handle
defence: the arena increments it on every allocation and never
resets it, so a handle from a destroyed or invalidated surface can
never alias a later allocation in the same slot.

## Arena configuration: fail-closed

The arena region comes from the firmware-reported offscreen offset
and length (`OffScreenMemOffset` / `OffScreenMemSize`) captured at
mode enumeration — the same fields VBEPROBE already reports. Before
the arena is configured, the driver verifies the region against
what it actually has mapped:

- The offscreen range must lie entirely inside the page-rounded
  mapped LFB size for the active mode.
- The offscreen range must not overlap the scanout region
  (`[0, scanout_end)`).
- Offset, length, and end are computed with checked arithmetic; any
  overflow, zero length, or inconsistency is a configuration
  failure.

`scanout_end` is the firmware-reported offscreen offset itself:
scanout occupies `[0, OffScreenMemOffset)` by the firmware's own
accounting. The driver cross-checks that account before trusting
it (decision 6): the offset must cover the whole reserved scanout
page set — one image page is the page-rounded scanline size
(`pitch * height`), and when the mode reports
`NumberOfImagePages > 1` the reservation runs through the last
flip page, i.e. `scanout_end` must be at least
`page_size * NumberOfImagePages`. An offset that falls short of
the reserved page set contradicts the firmware's other fields and
is a configuration failure like any other inconsistency; the arena
is never allowed to start inside memory a page flip can display.

On any inconsistency the driver fails closed: the arena stays
unconfigured, `VBE_CAP_SURFACES` stays clear in caps, and
CreateSurface returns `VBE_ERR_NOT_CONFIGURED`. There is no VRAM
probing to "find" a usable region and no mapping extension in
v1.1 — if the firmware fields and the mapped aperture disagree,
surfaces are simply unavailable for that mode. This matches the
standing evidence rule from the surfaces/upload/cursor notes:
reported total memory and BAR base do not establish an exclusive
usable offscreen range.

## Allocation policy

v1.1 allocations are scanline-pitch-matched only: a surface's pitch
equals the active mode's pitch, which is the only layout the
existing arena scanline allocator and cached-blit path support.
Packed (tight-pitch) surfaces are out of scope for v1.1 (decision
7). Placement is first-fit over the configured region with
no compaction; fragmentation is accepted and surfaces are freed
only by DestroySurface or wholesale invalidation. The table is the
arena's existing fixed capacity: **16 surfaces**. Allocation
geometry is validated with checked arithmetic before any slot is
claimed, and a failed CreateSurface writes nothing and consumes no
slot.

## Lifetime and error semantics

The surface ops add the two dedicated status codes listed under
"ABI changes" (decision 3), so a client can distinguish "your
handle died" from "your rectangle is wrong" and from "the driver
is full" — the reused-code alternative made all three
indistinguishable in a log:

- Arena not configured (including the fail-closed case above):
  `VBE_ERR_NOT_CONFIGURED`.
- Stale handle — destroyed, never issued, wrong serial, or issued
  before the last invalidation: `VBE_ERR_STALE_HANDLE`, with zero
  writes performed. This applies uniformly to DestroySurface,
  BlitSurface, and UploadSurface, so a double-destroy is simply a
  stale handle, not a special case.
- Invalid geometry (zero or overflowing dimensions, rectangles
  outside the surface or the visible mode):
  `VBE_ERR_INVALID_RECT`.
- Table full (a 17th surface) or no fitting free range in the
  arena: `VBE_ERR_NO_SURFACE_SPACE`.

Invalidation follows the mode lifecycle. A **successful** SetLfb,
ReleaseHw, or JLM detach invalidates all surfaces: every
outstanding handle becomes stale at once, because the scanout
geometry and the verified arena region it was allocated against no
longer hold. A **failed** reconfigure preserves existing surfaces —
the mode they belong to is still the active one, so destroying them
would punish the client for a change that never happened.

BlitSurface presents a surface rectangle onto the visible surface,
reusing the existing validated cached-blit planning (native pixel
format must match; byte width alone is not colour-format
conversion). As with the other drawing ops, validation completes
before any write, so a rejected blit leaves both the surface and
the screen unchanged. BlitSurface is purely VRAM-to-VRAM (surface
-> visible); it never reads client memory and has no reverse
direction (decision 1).

UploadSurface is the content path into a surface (decision 1). It
is op 7 with a surface destination: the same inline-payload
packet, the same payload cross-check against
`w * h * bytes_per_pixel`, the same `VBE_UPLOAD_MAX_BYTES` cap,
and the same conventional-memory containment rule, with the
destination rectangle validated against the surface's dimensions
instead of the mode's. The implementation shares op 7's validation
code rather than duplicating it. A stale handle is reported before
the payload is read, and a rejected upload writes nothing.

Handles are global to the single driver state; there is no owner
token (decision 5). The ABI therefore assumes **one client session
owns the display at a time** — the DOS reality this driver runs
in, and the same assumption the mode and arena state already rest
on. Any client that learns a handle can destroy or blit it; a
future multi-client revision must revisit this assumption
explicitly rather than discover it.

## Compatibility

v1.0 clients are unaffected: opcodes 0–7, their layouts, and the
caps structure do not change; bit 8 appears in a flags field v1.0
clients already treat as a mask, and the ABI minor bump passes the
existing compat check. The two new status codes are returned only
by opcodes 8–11, which v1.0 clients never issue. A v1.1 client on a v1.0 provider sees the
bit clear and the version at 1.0 and must fall back to its existing
path, exactly as upload clients already do for bit 7.

## Qualification plan

1. Host tests first: stale-handle fuzz (random and adversarial
   handle streams against the dispatcher-level surface table,
   asserting zero writes on rejection), table exhaustion (17th
   CreateSurface), fragmentation behaviour under first-fit with no
   compaction, invalidation on successful vs failed reconfigure,
   and the fail-closed configuration matrix (zero, overlapping,
   overflowing, and beyond-aperture firmware regions).
2. QEMU smokes: software-path BlitSurface with pixel readback —
   create, present, read back the visible surface and compare
   against a coordinate oracle, including pitch padding and
   neighbouring-pixel sentinels. QEMU has no Trident GE, so this
   proves the software path only.
3. Silicon, through the dynabook-agentd coordinator (fixed adapter,
   pinned hashes, collected evidence — never ad-hoc staging): the
   FLTK14 harness exercises surfaces on the DynaBook with
   sentinel-pixel checks around every blit, stale-handle attempts
   against live surfaces, and an acquire/release audit across a
   mode change. Hardware pass is claimed only on that collected
   evidence.

## Decisions

The eight questions this design originally left open were ruled on
2026-11-30 (Decision, adopting the review recommendations in
full). The body above already reflects each ruling; this section
is the record.

1. **Content path — a fourth op.** UploadSurface (op 0x000B) is
   the content path into a surface, reusing op 7's upload
   machinery and validation. BlitSurface stays purely
   VRAM-to-VRAM, with no reverse direction and no flag grafted
   onto op 7. This was the question that gated implementation.
2. **Capability granularity — one cap bit.** `VBE_CAP_SURFACES`
   (1 << 8) covers all four surface ops. No hardware/software
   split bit: the backend byte already tells a client which engine
   is live, and a distinction no client branches on can be added
   in a later minor version if a consumer ever needs it.
3. **Error codes — dedicated codes.** `VBE_ERR_STALE_HANDLE` (9)
   and `VBE_ERR_NO_SURFACE_SPACE` (10) are added, overriding the
   draft's reused-code choice: a stale handle, a bad rectangle,
   and a full driver must be distinguishable in a log.
4. **Mapping — fail-closed, existing mapping only.** v1.1 never
   extends the VRAM mapping to reach a firmware region beyond it;
   a region that does not verify against the mapped aperture
   leaves surfaces unavailable for that mode.
5. **Handle ownership — no owner token.** Handles are global to
   the single driver state. The single-client assumption is
   documented in "Lifetime and error semantics" as an explicit
   ABI assumption, to be revisited by any future multi-client
   revision.
6. **`scanout_end` — firmware offset, cross-checked, whole page
   set.** `scanout_end` is the firmware-reported offscreen offset,
   verified against the page-rounded mapped size and required to
   cover the entire reserved image-page set (through the last
   flip page when `NumberOfImagePages > 1`). Any inconsistency
   fails closed.
7. **Packed surfaces — scanline-pitch only in v1.1.** Packed
   tight-pitch surfaces would need stride-converting blit paths
   that do not exist yet; they are deferred beyond v1.1.
8. **Cap bit threshold — functional correctness suffices.** Bit 8
   is advertised when the surface ops are functionally correct,
   software path included; wherever the hardware path serves a
   blit, its result must be pixel-identical to the software
   result.
