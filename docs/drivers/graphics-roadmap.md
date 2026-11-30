# Ferric graphics roadmap

## Principles
- Keep native BIOS INT 10h, direct VGA/VRAM, DAC, planar and banked VBE access working for unmodified DOS binaries. Do not hook or virtualize these paths by default.
- VBE.JLM is an opt-in acceleration provider, not a replacement for the OEM BIOS. No graphics ownership or MMIO enablement at idle; release/restore before handing control to legacy software.
- Preserve the 386 baseline and ABI 1.0 layouts/opcodes. Add negotiated capabilities and new opcodes for extensions. No mandatory SIMD, SSE or 3D.
- Reference machine: Dynabook SS2000M, Trident 1023:8820 rev 82, VBE 2.0, reported 16 MiB VRAM, LFB FC000000, MMIO FBC00000. See ferric-dos docs/hardware/dynabook-ss2000m-vbe.txt and PCI resources. Do not infer usable VRAM from BAR sizes.

## Phase 1: correctness and lifecycle (P0)
- [x] Reject unsupported software ROPs; test framebuffer unchanged.
- [x] Return hardware errors rather than immediately writing through CPU after timeout; synchronize unsupported fallback.
- [ ] Persistent fault quarantine; recover only after verified idle/reset; explicit software-only policy, including direct client LFB writes.
- [ ] Validate PM pointers using Jemm/DPMI contracts or conventional-memory bounce buffers; serialize dispatcher and shared stack; validate mapped address ranges and physical apertures.
- [ ] Transactional mode configuration; verify pitch/register encodings against Linux/X.Org and silicon; restore VGA/CRTC state, invalidate stale modes, unmap on detach and rollback.
- [ ] Add diagnostics, counters and bounded failure handling; test injected timeouts and mixed CPU/GPU access.
Gate: host tests, 386 JLM build, emulator smoke, Dynabook repeated mode changes and 60-minute stress; no hardlocks or pixel mismatches.

## Phase 2: legacy compatibility (P0, parallel after baseline)
- Record baseline without JLM, with idle JLM, and after accelerated client exit.
- Qualify BIOS text modes, mode 13h, planar Mode X, DAC palette, retrace, VBE 4F00/01/02/05/06/07/09 where BIOS supports them, banked/LFB and 15-bit RGB555. Do not advertise unsupported firmware features.
- Verify real DOS and DPMI clients; test Jemm and HDPMI32i combinations. Legacy games must not inherit active accelerator state.
- Test Doom/Doom II, Transport Tycoon Deluxe, Descent/Descent II, Duke Nukem 3D, Quake; record exact edition, video settings, boot profile and exit-to-text behavior. Test audio and networking concurrently where applicable.
Gate: no new regression relative to unmodified BIOS boot; report unsupported game/mode combinations separately.

## Phase 3: throughput (P1)
- Benchmark 8/16/24/32-bit fills, overlapping copies, CPU upload, dirty rectangles and command batching; compare against BIOS/DPMI LFB baseline.
- Implement aligned packed stores and optional runtime dispatch; investigate write combining only with safe memory-type coordination and opt-in qualification.
- VBEBENCH: verify pixels and guard regions; report throughput and latency, timeout/recovery, repeated mode transitions. No fabricated hardware results.

## Phase 4: modern API and GUI SDK (P1)
- Negotiate ABI extension for surfaces, explicit format masks, stride, ownership/generation, upload/download, clip, dirty presentation, sync, and off-screen allocation bounded to proven VRAM.
- Keep fonts, alpha compositing, glyph caches, events, clipboard and windowing in GUI SDK where possible; driver provides low-level accelerated operations and deterministic CPU fallback.
- Integrate FLTK 1.4+ DOS backend through ferric-gui-sdk, then Dillo and SDL/Allegro adapters. Test text, images, clipping, resize, scrolling, cursor, modal windows and exit recovery.
Gate: FLTK demos plus Dillo local pages, network pages, sustained interaction, A/B software vs accelerator and no hardlocks. Avoid requiring 3D acceleration.

## Phase 5: hardware breadth (P2)
- Generic VGA/banked VBE/LFB first, emulator Bochs VBE as test platform, then S3, Cirrus, ATI, Intel as hardware and documentation permit. Separate chipset-specific modules and capability flags.
- Only qualify physical hardware with actual silicon evidence; virtual results are not silicon qualification.

## Phase 6: optional extensions (P3)
Hardware cursor, page flipping, VRAM caches, optional accelerated primitive extensions, power management. Evaluate 3D independently; classic software-rendered DOS games do not require it.

## Release discipline
Draft PRs until host/build/smoke checks pass. Maintain baseline artifacts and rollback boot profiles. Hardware tests must be performed before enabling experimental features by default. Keep the support matrix evidence-based.

## Phase 3–6 development checkpoint (unmerged)
- Packed software fills, RGB555 and CPU/GPU/upload benchmark source implemented in PR #4; driver build and real benchmarks pending.
- Visible image-upload opcode and opt-in SDK consumer implemented; portable SDK upload planner passed 320 sanitizer-checked cases. Full target/runtime qualification pending.
- Offscreen allocator, packed/pitched cache surfaces, translated hardware blit backend and Trident cursor session implemented as experimental host-testable modules. No live offscreen mapping, cursor capability, or default enablement. Firmware offscreen/page report now captured by VBEPROBE; review actual target evidence before wiring production ownership.
- See [extension qualification plan](vbe-surfaces-upload-cursor.md) for the precise boundaries and gates. Do not mark offscreen/cursor production support complete until target mapping and silicon qualification pass.
