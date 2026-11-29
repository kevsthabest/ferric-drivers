# Offscreen surfaces, packed upload and experimental Trident cursor

## Status and compatibility

This is a development slice, not a hardware-qualified release. ABI 1.0 layouts and opcodes 0–6 are unchanged. New capability bit 7 (0x80) negotiates opcode 7; old clients remain compatible. The production upload path targets **visible** framebuffer rectangles only. The offscreen and cursor modules are compiled and host-testable but deliberately not wired to the JLM dispatcher or advertised in capabilities. The SDK continues using its existing software cursor. No new default graphics policy or VGA BIOS hook.

## Packed image uploads

VbeUploadReq is 16 bytes, then exactly payload_bytes of tightly packed native-format pixels (x/y/w/h u16, payload_bytes/reserved u32; reserved=0). Limit 4096 bytes. ES:DI in V86 or flat EDI pointing into caller-owned conventional bounce storage in PM32. The entire header and payload must fit 0x500..0xA0000; no nested pointer. Destination rectangle and stride are checked before writes; invalid requests leave VRAM unchanged. The provider waits for active 2D hardware to become idle and uses aligned volatile CPU stores, preserving pitch padding and neighboring pixels. No DMA or native color-image FIFO claimed. Return is synchronous. Software fallback does not require GPU readiness.

GUI SDK branch feat/negotiated-vbe-upload implements DILLO_FERRIC_ACCEL=1 + DILLO_FERRIC_UPLOAD=1 (disable MMX/SSE for this experiment). It uses the actual DJGPP transfer-buffer capacity and guards; splits wide rectangles horizontally and vertically; records payload bytes/calls. Legacy capability absence selects the existing direct LFB path. Failure stops presentation rather than retrying writes while ownership is uncertain. Keep the option off by default until measured.

VBEBENCH /G now includes negotiated upload verification on providers advertising 0x80: malformed payload rejected with unchanged visible screen, valid 16x16 upload checked against coordinate oracle including unaffected pixels, upload_verified=1. Old providers print 0 (skipped). This is a correctness check, not upload throughput.

## Offscreen storage

VramArena is fixed-capacity (16 handles), supports arbitrary power-of-two alignment up to 4096 for packed surfaces and scanline-aligned, pitch-matched cached surfaces for 2D. Checked arithmetic, first-fit reuse, serial-checked handles, explicit invalidation on mode change, exact upload lengths and row-padding preservation. The handle is scoped to its arena; no memory is automatically mapped. CPU cache presentation and experimental Trident hardware blit planning are available. The native pixel format must match (byte width alone is not color-format conversion). Hardware plan checks virtual source coordinates, pitch and conservative 4096-row ceiling; no GPU MMIO is enabled by the allocator. Trident2dEngine::blit_cached reuses the existing hardware BitBLT sequence after validation.

VBEPROBE now reports raw firmware OffScreenMemOffset, OffScreenMemSize (KiB), and NumberOfImagePages. Reported 16 MiB total memory and PCI BAR base do **not** establish an exclusive usable offscreen range. Capture these fields for each target mode; cross-check scanout/page allocation, BAR aperture and chipset reservations. If fields are zero, inconsistent or unproven, do not allocate or extend the mapping. Only a separately qualified, exclusive mapped window may configure the arena. A live driver ownership/handle protocol and mapping integration remain pending that evidence.

## Experimental hardware cursor

TridentCursor session accepts a chipset-native 1024-byte 64x64 two-color image (MSB-first, swapped mask/source, 32-bit interleave); reserves a 1 KiB-aligned offscreen allocation, caps initial cursor storage below 4 MiB - 4096, rejects 8bpp and active prior cursor ownership, checks previous hidden image overlap, handles partial negative clipping and fully offscreen hide, supports foreground/background colors and position. Saves CRTC 0x40–0x50, hides then restores them on release before freeing storage. Caller must have exclusive verified aperture and enabled MMIO for entire lifetime. Adapter uses existing MMIO CRTC mirror, whose cursor-register behavior is unverified on the target. No public hardware-cursor capability or SDK activation until qualified.

Reference for register behavior and native image packing: [X.Org xf86-video-trident, trident_dac.c](https://github.com/freedesktop-unofficial-mirror/xorg__driver__xf86-video-trident/blob/master/src/trident_dac.c) (TridentShowCursor, TridentHideCursor, TridentSetCursorPosition, TridentSetCursorColors, TridentLoadCursorImage, TridentHWCursorInit). [xp_accel.c](https://github.com/freedesktop-unofficial-mirror/xorg__driver__xf86-video-trident/blob/master/src/xp_accel.c) documents monochrome CPU color expansion, not proof of full-color host DMA. Do not guess an image-write register protocol.

## Qualification order

1. Build driver/diagnostics in pinned Ferric container; run host ABI/VBE tests (including upload, arena, cache and cursor mocks), 386 purity, QEMU VBEPROBE/VBECTL/VBEBENCH CPU/upload smokes. Record hashes and logs. Check existing benchmark commands and old ABI.
2. Capture read-only VBEPROBE on Dynabook console, with no acquired provider. Keep known-good boot and binaries. Review reported offscreen/page data before any extra VRAM mapping or cursor programming.
3. Test new visible upload with VBEBENCH /G at 640/800/1024, including /S where available. Require zero mismatches/errors, successful release, upload_verified=1; MCBCHECK before/after. Run from console, not AGENTD EXEC.
4. Build and pin SDK branch separately in a Dillo diagnostic consumer. Compare direct LFB, negotiated upload, MMX and SSE independently at identical pages/geometry; measure total presentation time, upload bytes and calls; verify MCB/guards and clean release. No assumed speedup.
5. Only once offscreen ownership is proven, integrate mapped arena into a test-only client; verify boundary/alias/padding sentinels, cache reuse and GPU readback, then cursor shape, hotspot/clipping, hide/show, release and register restoration. Never perform unsafe VRAM probing. Requalify Doom and TTD, and do extended Dillo runs before enabling any new feature by default.

Local verification: isolated SDK C99 header and C++11 planner tests passed under ASan/UBSan, 320 complete rectangle-coverage cases, exact Git blob hashes matched. Rust, NASM, DJGPP, Docker and QEMU are not present in this execution environment; driver, DOS runtime and hardware tests remain pending.
