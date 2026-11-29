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

Pending: finer-grained timer, explicit 16/32bpp selection, repeatable GPU readback benchmark, upload and overlap throughput, pitch padding sentinels. Source implementation is not yet build-qualified.
