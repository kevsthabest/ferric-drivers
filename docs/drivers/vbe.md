# VBE — VBE.JLM

A standalone JLM (`crates/ferric-vbe`, DDB device `0xFD04`) that
gives DOS programs a VBE linear framebuffer with 2D acceleration.
It is the most self-contained module in this repository: its only
dependency is `crates/abi` — zero dependency on the core — and it
needs nothing at runtime beyond Jemm itself. The versioned client
contract is `crates/abi/src/vbe_abi.rs`; the current ABI version
is **v1.4** (`0x0001_0004`). v1.0 clients keep working: every
phase since v1.0 has been a minor bump that only adds ops.

## Two engines, one interface

- **Software engine** (`src/sw_2d.rs`) — an original, generic
  linear-framebuffer implementation of the full op set. It works
  against any VBE mode with a linear framebuffer inside the
  envelope below.
- **Trident hardware engine** (`src/trident_2d.rs`) — register-level
  acceleration for the **Trident CyberBlade XP** (`1023:8820`)
  Graphics Engine, dispatched behind the same interface with
  automatic fallback to the software engine. This part is
  chip-specific by nature; the register definitions were verified
  from the Linux tridentfb driver and the X.Org xf86-video-trident
  driver (see `NOTICES.md`).

## The honest envelope

What this driver actually serves, as implemented — not "any
VBE 2.0+ mode":

- LFB modes only. Banked window control exists as an op solely
  to return the spec-mandated failure in LFB modes.
- Mode width up to **4096** pixels; LFB size up to **32 MiB**.
- Depths **8, 15, 16, 24 and 32 bpp**, as implemented per op
  (the hardware engine's ROP3/pattern paths are depth-complete;
  the software engine covers the same set).
- Hardware acceleration is CyberBlade XP-specific. On any other
  VBE adapter the software engine serves the same ABI.

## Op table (ABI v1.4)

| Op | Name | Since | Notes |
|---:|---|---|---|
| 0x00 | Ping | v1.0 | |
| 0x01 | GetCaps | v1.0 | Capability bits below |
| 0x02 | SetLfb | v1.0 | Registers the mode and LFB |
| 0x03 | FillRect | v1.0 | Full ROP3 truth table since v1.4 |
| 0x04 | BitBlt | v1.0 | Full ROP3 truth table since v1.4 |
| 0x05 | Sync | v1.0 | |
| 0x06 | ReleaseHw | v1.0 | |
| 0x07 | Upload | v1.0 | Negotiated packed upload (Phase 1) |
| 0x08 | CreateSurface | v1.1 | Offscreen surface in the VRAM arena |
| 0x09 | DestroySurface | v1.1 | Stale handles refuse with `STALE_HANDLE` |
| 0x0A | BlitSurface | v1.1 | |
| 0x0B | UploadSurface | v1.1 | |
| 0x0C | ConfigureArena | v1.1 | Verifies firmware offscreen fields |
| 0x0D | CursorAcquire | v1.2 | Hardware cursor session |
| 0x0E | CursorSetImage | v1.2 | |
| 0x0F | CursorSetColors | v1.2 | |
| 0x10 | CursorMove | v1.2 | |
| 0x11 | CursorShow | v1.2 | |
| 0x12 | CursorHide | v1.2 | |
| 0x13 | CursorRelease | v1.2 | Restores saved CRTC state |
| 0x14 | SetDisplayStart | v1.3 | Refused while a cursor session pins the flip pool |
| 0x15 | GetDisplayStart | v1.3 | |
| 0x16 | SetScanline | v1.3 | Adopts the pitch; truthful write-back |
| 0x17 | GetScanline | v1.3 | |
| 0x18 | SetDacFormat | v1.3 | See DAC note below |
| 0x19 | GetDacFormat | v1.3 | |
| 0x1A | SetPaletteData | v1.3 | |
| 0x1B | GetPaletteData | v1.3 | Returns `UNSUPPORTED` by design — the refusal VBE 3.0 expressly permits, until a proven DAC readback route exists |
| 0x1C | WindowControl | v1.3 | Deliberate `INVALID_MODE` in LFB modes (spec-mandated) |
| 0x1D | GetCurrentMode | v1.3 | |
| 0x1E | SetPowerState | v1.3 | See power note below |
| 0x1F | GetPowerState | v1.3 | |
| 0x20 | PatternFill | v1.4 | Monochrome 8×8 pattern, opaque or transparent |
| 0x21 | DrawLine | v1.4 | Axis-aligned, drawn as a 1-pixel solid fill |

Fill convention for ROP3 fills: the pattern operand is the
foreground colour and S is defined as P, so any ROP3 byte is
rewritten to the S-independent byte computing the same function
before it reaches the Graphics Engine, which has no framebuffer
source in a solid fill.

## Capability bits

Advertised by GetCaps. "Default" is what the qualified
CyberBlade XP build advertises today; a family moves into
default only after its silicon leg passes.

| Bit | Name | Default | Note |
|---:|---|---|---|
| 0 | SW_2D | yes | |
| 1 | HW_TRIDENT_2D | yes | |
| 2 | FILL_RECT | yes | |
| 3 | BIT_BLT | yes | |
| 4 | LFB_MAPPED | yes | |
| 5 | PM32_API | yes | |
| 6 | RGB555_SW | yes | |
| 7 | UPLOAD | yes | |
| 8 | SURFACES | yes | |
| 9 | HW_CURSOR | yes | |
| 10 | DISPLAY_START | yes | Silicon leg 2026-12-01 |
| 11 | SCANLINE | yes | Silicon leg 2026-12-01 |
| 12 | DAC_FORMAT | **no** | SetDacFormat(8) answers with a truthful write-back of 6: this hardware has no 8-bit DAC switch. Implemented and host-tested; the cap stays dark rather than claim a switch that does not happen |
| 13 | PALETTE | yes | Silicon leg 2026-12-01 |
| 14 | POWER | **no** | GetPowerState reports mask=0 on this hardware (pmver=16, no settable states). Implemented and host-tested; cap dark |
| 15 | ROP3 | yes | Silicon-qualified 2026-12-01 |
| 16 | PATTERN_FILL | yes | Silicon-qualified 2026-12-01 |
| 17 | DRAW_LINE | yes | Silicon-qualified 2026-12-01 |

## Clients

In `crates/cbprobe`: **VBEPROBE.COM** (mode enumeration and
diagnostics), **VBECTL.COM** (mode setting / control),
**VBEDIAG.COM** (diagnostics), **VBEBENCH.COM** (the upload
benchmark — the Phase 1 qualification instrument), and the
per-phase qualification clients **VBESURF**, **VBECURQ**,
**VBESTART**, **VBESCAN**, **VBEPAL**, **VBEPM** and
**VBEACCQ**, each of which doubles as the executable record of
its family's silicon leg.

## Support matrix

| Feature | Status |
|---|---|
| Mode enumeration, LFB mode set | Hardware-qualified (Stage G, DynaBook) |
| FillRect / BitBlt (SRCCOPY class) | Hardware-qualified |
| Negotiated Upload (op 7) | Hardware-qualified (Phase 1) |
| Arena surfaces (ops 8–12) | Hardware-qualified (VQ run: pixel-exact, stale-handle refusals) |
| Hardware cursor (ops 0x0D–0x13) | Hardware-qualified (VCURQ run) |
| Display start, scanline, palette (Phase 4) | Hardware-qualified 2026-12-01 |
| ROP3 fills/blits, pattern fill, DrawLine (Phase 5) | Hardware-qualified 2026-12-01, gate pin VBE-V14D.JLM |
| DAC format | Host-tested only — no switchable hardware path on the qualified machine; cap dark |
| Power states | Host-tested only — mask=0 on the qualified machine; cap dark |
| GetPaletteData | Deliberate `UNSUPPORTED` (see op table) |
| SRCMONO colour expansion; dashed/general lines | Design only (Phase 5 bring-up designs, no code) |
| FLTK14 consumer harness for surfaces | Not built — SDK-side work, tracked with the gui-sdk |

The landing record, per-phase design notes and gate pins live
in `PLAN.md` and `docs/phase2-arena-surfaces.md` /
`docs/phase4-vbe-core-ops.md` in this repository.

## DOS games and the exact 16-bpp check

A game that calls BIOS VESA `INT 10h` directly does not need VBE.JLM.
The game still depends on the modes advertised and implemented by the
machine's BIOS. VBE.JLM is an opt-in provider for clients that explicitly
use its ABI; loading it does not add modes or accelerate ordinary VESA games.

For a high-colour linear-framebuffer check, run `VBECTL 800 /S /Q` with
HDPMI32i loaded. `/S` requires a 16-bpp mode rather than preferring 32 bpp;
`640` and `1024` select the other supported test resolutions. PASS requires
white border and non-white interior pixel readback, confirmation that the
BIOS is back in mode 3, and clean DPMI mapping/selector release. The
`/M` map-only path is labelled separately and proves no pixel writes.

`crates/cbprobe/qemu_vbe_game_path_smoke.py` exercises this path on QEMU std
VGA without Ferric.JLM: BIOS-only, with an idle VBE.JLM, and after unloading
it. A separate `VBECTL 800 /S /B /Q` leg runs before HDPMI32i starts: it
checks native BIOS window A geometry and both `4F05h` bank selections,
verifies that two non-overlapping windows preserve distinct words, and
confirms text-mode restore. No VBE.JLM hooks are involved. It is a probe
of the standard read/write VGA aperture, not support for every window
geometry, and it does not verify gameplay, colour accuracy, performance,
or real-hardware compatibility.

The [checked-in DynaBook VBE capture](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-vbe.txt)
lists Trident's reported 16-bpp LFB modes: 640×480 at `0110h`/`0111h`,
800×600 at `0113h`/`0114h`, and 1024×768 at `0116h`/`0117h`. It
does not record component masks or bank window geometry. The recorded
`/M` runs mapped 32-bpp LFBs; do not infer an exact 16-bpp colour
format, banked readback, or a successful game from that capture.

### Reproduce the game-mode check

Run the VBE game-mode workflow or reproduce it in the pinned build container:

```sh
sh crates/ferric-vbe/build.sh
nasm -f bin -o out/VBECTL.COM crates/cbprobe/asm/vbectl.asm
sh scripts/build-freedos-qemu-floppy.sh out/vbe-freedos.img
python3 crates/cbprobe/qemu_vbe_game_path_smoke.py out/vbe-freedos.img /opt/freedos/hdpmi/hdpmi32i.exe
```

The disposable boot checks the banked window without DPMI, then native
16-bit LFB modes with no provider, with VBE.JLM present, and after unload.
`/S` checks the exact RGB565 direct-color mask sizes and positions instead
of assuming every reported 16-bpp mode is RGB565. VBE 3 linear tests use the
linear masks and pitch; the banked test uses the banked fields and skips modes
that set the window-unavailable bit. A synthetic BIOS regression exercises
these decisions on the same binary, including 5:5:5 reported as 16 bpp.

No Ferric.JLM, protected-mode game or physical DynaBook is part of the
workflow. A green run publishes the serial transcript and the exact tested
`VBECTL.COM` candidate with its source commit and checksum manifest. Matching
these pins is input to an isolated hardware qualification, not a hardware pass.
