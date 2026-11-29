# VBEBENCH: CPU linear framebuffer baseline

Built as VBEBENCH.COM by crates/cbprobe/build.sh, sharing VBECTL's mode discovery, HDPMI32i mapping, selector setup and cleanup. Run from the DOS console, with no acquired Ferric provider. It changes the video mode, overwrites visible VRAM, then returns to text mode. Do not run inside AGENTD EXEC (known protected-mode child issue).

Commands: VBEBENCH 640, VBEBENCH 800, VBEBENCH 1024. Prefers 32bpp; falls back to 16bpp. The first benchmark is CPU-only, not a GPU speed measurement.

Output fields (all counters hexadecimal):
- mode: actual width, height and bpp (decimal).
- write_bytes: 32 passes × width × height × bytes/pixel, excluding row padding.
- write_ticks: BIOS ticks for the 32 packed-store full-screen fills, including timing overhead.
- verify_ticks: ticks for a separate full-screen comparison, including pattern calculation.
- mismatches: count of pixels different from the coordinate-dependent pattern. Nonzero exits 1.
- errors: decimal 0/1, flags BIOS timer or DPMI cleanup errors (nonzero exits 1).

Approximate write throughput in decimal MB/s = write_bytes × 18.2065 / write_ticks / 1,000,000. Zero ticks means timing resolution insufficient; report no throughput. Verify timing includes CPU arithmetic and is not raw VRAM read bandwidth. 16-bit patterns are not globally unique; 32-bit patterns use distinct visible coordinates for the supported modes. This test does not prove padding integrity or correctness of GPU fills/overlapping blits.

Qualification:
1. Build in pinned Ferric container. Run existing VBECTL smoke to verify no regression.
2. Boot fresh QEMU image with matching VBEBENCH, HDPMI32i, no provider acquired. Check zero mismatches at 640/800/1024; verify clean exit.
3. Repeat on Dynabook console, MCBCHECK before/after; record complete output and exact revisions. Do not interpret QEMU throughput as silicon throughput.
4. Compare CPU fill rates to later GPU benchmark using identical geometry and pixel format. Validate GPU pixels separately, including untouched neighbors and overlapping blits, before trusting speed.
5. Keep accelerated application options opt-in, preserve Doom/TTD baseline. No default video policy changes in this slice.

## GPU path (experimental)
Load the qualified VBE.JLM, then run VBEBENCH 640 /G, 800 /G, 1024 /G. Add /S to force 16bpp (also works for CPU mode). Run from console; provider must be idle and identify 1023:8820. GPU mode refuses software fallback. It uses DPMI simulated real-mode far calls, not PM heap pointers.

The GPU test times 32 full-screen fills (same logical write volume as CPU mode), synchronizes and verifies every visible pixel. It then reseeds the surface for each 64x64 overlapping copy in six directions, verifies the expected destination against the original source coordinate pattern, and checks all unaffected visible pixels. Finally it times 32 non-overlapping top-half to bottom-half copies, syncs, and verifies the full surface again. 32-bit comparisons ignore the reserved high byte. 16-bit coordinate patterns can collide.

GPU output: write_ticks (hex), copy_ticks (hex), copy_verified (decimal 0/1), overlap_cases (decimal, must equal 6), mismatches (hex, must be zero), release_failed and errors (decimal, must be zero).
Logical fill throughput = width * height * bytes_per_pixel * 32 * 18.2065 / ticks / 1e6 MB/s.
Logical copy throughput = width * floor(height/2) * bytes_per_pixel * 32 * 18.2065 / ticks / 1e6 MB/s. This counts destination bytes, not total bus traffic. Zero ticks is insufficient timing resolution. Do not compare unlike resolutions or depths. A failure skips text-mode restore if release failed; reboot rather than issue a video BIOS call.

Pending: build and QEMU CPU smoke, physical Trident GPU qualification, finer timer, cold full-frame uploads and row-padding sentinels. No new driver or ABI behavior is required by the benchmark.

## CPU RAM-to-VRAM uploads (/U)
Run VBEBENCH 800 /U or VBEBENCH 800 /U /S. The source is a precomputed conventional-memory row (at most 4096 bytes), reused for every visible scanline across 32 passes. Uses 386 REP MOVSD for 32bpp and REP MOVSW for 16bpp. All visible pixels are compared after the upload; row padding is not written or checked. The result measures hot-source streaming, not cold full-frame RAM, DMA, MMX or SSE. /U and /G are mutually exclusive. Output is VBEBENCH UPLOAD mode=..., write_bytes(hex), write_ticks, mismatches, errors. The CPU throughput formula above applies. The QEMU smoke now includes three upload resolutions and an explicit 16-bit upload.

## Software packed fills and RGB555
The production software renderer now uses aligned volatile 32-bit writes with byte prefixes/tails and a 12-byte repeating RGB888 pattern. Full-width contiguous fills use one span; pitched rectangles never include padding. The ABI 1.0 layout and version remain unchanged: capability bit 6 (VBE_CAP_RGB555_SW = 0x40) advertises new 15-bit packed support; 15-bit pixels occupy two bytes. A 16-bit descriptor with red_shift=10 (RGB555 storage) also selects software on Trident. Existing RGB565 and other formerly supported hardware paths are unchanged. Native fill values are packed words, not converted RGB colors; bit 15 of a caller-supplied RGB555 word is preserved. Clients must query the new bit before requesting bpp=15 on older providers. The GUI SDK has not been changed to consume the capability.

Regression matrix: 500 fill scenarios (5 depths × 5 padding values × 4 alignments × 5 geometries), and 120 snapshot-based blit scenarios (5 depths × 4 padding values × 6 directions). Both check the entire backing allocation, including unchanged bytes. Build qualification must rerun ABI and VBE host tests, 386 purity checks, all existing QEMU smokes, and the new benchmark. Then rerun physical graphics memory qualification before merging production changes. Do not infer hardware fill speed from the direct CPU benchmark; the software provider path needs a separate measured baseline.
