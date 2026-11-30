# Arena-backed offscreen surfaces (ABI v1.1) — design

## Status and scope

Design only; nothing in this document is implemented or advertised
yet. Phase 2 of PLAN.md wires the existing `VramArena` and its
cached-blit path to the JLM dispatcher: today the arena is compiled,
host-tested, and unreachable — no opcode allocates, destroys, or
blits an offscreen surface. This design adds three ops, one
capability bit, and a minor ABI bump. It deliberately does not
extend the VRAM mapping, probe VRAM, or change any v1.0 behaviour.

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
  is invisible to them.

New opcodes, dispatched like the existing ops via the
`INT 2Fh AX=1684h BX=0xFD04` entry point, status in `EAX`/`AX` as
usual:

- `AX = 0x0008`: CreateSurface (`ES:DI` in V86, flat `EDI` in PM32
  -> `VbeCreateSurfaceReq`)
- `AX = 0x0009`: DestroySurface (-> `VbeDestroySurfaceReq`)
- `AX = 0x000A`: BlitSurface (-> `VbeBlitSurfaceReq`)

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
Packed (tight-pitch) surfaces are out of scope for v1.1 (see open
question 7). Placement is first-fit over the configured region with
no compaction; fragmentation is accepted and surfaces are freed
only by DestroySurface or wholesale invalidation. The table is the
arena's existing fixed capacity: **16 surfaces**. Allocation
geometry is validated with checked arithmetic before any slot is
claimed, and a failed CreateSurface writes nothing and consumes no
slot.

## Lifetime and error semantics

No new error codes in this design; the surface ops reuse the
existing v1.0 code set:

- Arena not configured (including the fail-closed case above):
  `VBE_ERR_NOT_CONFIGURED`.
- Stale handle — destroyed, never issued, wrong serial, or issued
  before the last invalidation: `VBE_ERR_INVALID_RECT`, with zero
  writes performed. This applies uniformly to DestroySurface and
  BlitSurface, so a double-destroy is simply a stale handle, not a
  special case.
- Invalid geometry (zero or overflowing dimensions, blit
  rectangles outside the surface or the visible mode):
  `VBE_ERR_INVALID_RECT`.
- Table full or no fitting free range: reported through the same
  reused code set (see open question 3).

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
the screen unchanged.

## Compatibility

v1.0 clients are unaffected: opcodes 0–7, their layouts, and the
caps structure do not change; bit 8 appears in a flags field v1.0
clients already treat as a mask, and the ABI minor bump passes the
existing compat check. A v1.1 client on a v1.0 provider sees the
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

## Open questions

The following are recorded as open. They are not resolved by this
document and each needs an explicit Decision before or during
implementation; question 1 gates implementation outright.

1. **Content path.** How does content get *into* a surface in
   v1.1 — a fourth op (an upload-to-surface variant), a flag on
   the existing op 7 upload, or a reverse direction on
   BlitSurface (visible -> surface)? Until this is answered, a
   created surface can only be presented, not filled through the
   ABI, so implementation cannot start.
2. **Capability granularity.** One cap bit (`VBE_CAP_SURFACES`),
   or separate bits for hardware-backed (`blit_cached` via the GE)
   vs software-served surfaces, so a client can tell which path a
   blit will take?
3. **Error codes.** Keep the reused v1.0 codes (stale handle as
   `INVALID_RECT`, exhaustion through the same set), or add
   dedicated `VBE_ERR_STALE_HANDLE` (9) and
   `VBE_ERR_NO_SURFACE_SPACE` (10) so clients can distinguish
   "your handle died" from "your rectangle is wrong"?
4. **Mapping.** Fail-closed inside the existing LFB mapping (as
   designed above), or may a future revision extend the mapping to
   cover a verified firmware region beyond it?
5. **Handle ownership.** Handles are global to the single driver
   state — any client that learns a handle can destroy or blit it.
   Acceptable for single-session DOS, or does v1.1 need an owner
   token checked per op?
6. **`scanout_end` definition.** How is the end of scanout defined
   when the firmware reserves multiple image pages
   (`NumberOfImagePages` > 1) — first page only, or the whole
   reserved page set excluded from the arena?
7. **Packed surfaces.** Scanline-pitch-matched allocations only in
   v1.1 (as designed above), or packed tight-pitch surfaces as
   well? The arena already supports packed allocation for the
   cursor path; the cached-blit path does not.
8. **Cap bit threshold.** Does advertising `VBE_CAP_SURFACES`
   require the Trident hardware path to be live, or does the
   software-served path alone justify setting the bit?
