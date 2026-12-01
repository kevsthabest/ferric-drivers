# Aligned vendor and capture comparison

VERIFIED: `tools/firmware-analyzer/aligned_compare.py` compares bytes at an explicit shift and reports aligned exact block matches. It requires a complete candidate to fit within the reference at the requested shift. For unique-block matching it indexes reference blocks aligned from offset zero, excludes candidate blocks with fewer than 16 distinct byte values by default, and counts a match only when that exact block occurs once among aligned reference blocks. This filter is a heuristic, not proof that the bytes are code or non-padding. Unaligned matches and repeats are not counted. Results reflect these two files, not runtime selection or hardware provenance.

Reference HIGHROM.BIN: 524288 bytes, SHA-256 `24af68a2df6828fab9734910a776e1fbab2add7ecf2ef44eb17bf3377e36212a`. The three candidate files are each 368640 bytes:

| Candidate | SHA-256 | Equal bytes at +0x20000 | Unique exact 256-byte matches at +0x20000 |
| --- | --- | ---: | ---: |
| v15.bin | `dbacc9e31c9e3027de6f305b7ba0706056f1fb0bc105ecdeafc6175195e8628d` | 128659 | 18 |
| v16.bin | `15312362bfc319bd531f99a8870c99e466f044b24522f74ccff35af3d82aa404` | 128657 | 18 |
| v17.bin | `6ddaed915cade8f22a9a80704aa1fd955075b894214c738a557f908b221ecb46` | 128590 | 18 |

All unique exact block matches under these parameters have reference offset minus candidate offset 0x20000. This corroborates a local shared-byte displacement, while the substantial mismatch and sparse exact blocks do not establish that every region is displaced or that the vendor data is a complete physical ROM image. Equal-byte counts include repeated and padding bytes. The candidate files are preexisting decoded artifacts; their decoding provenance and the mapping between the updater's dynamic composite and these files remain unverified. HIGHROM is a BIOS-mediated memory capture, not an independent flash-chip read.

Reproduce, for example: `python tools/firmware-analyzer/aligned_compare.py firmware/original/HIGHROM.BIN firmware/vendor/v15.bin --shift 0x20000`. Local machine-readable reports are `exports/comparisons/v15-highrom-256.json`, `v16-highrom-256.json`, and `v17-highrom-256.json`; these are Git-ignored. Do not publish captures or reports without review.

## Conditional table arithmetic against HIGHROM

The selector-0, header-mask 0x2fc table arithmetic documented in updater-stub.md predicts two contiguous groups of decoded payload slices: payload 0x00000..0x57fff to composite offsets 0x20000..0x77fff, and payload 0x58000..0x59fff to composite 0x7a000..0x7bfff. This conditional buffer layout is not yet a physical mapping. As a byte-level observation only, comparing those groups at the same offsets in HIGHROM gives v15 121722/360448 and 7302/8192 equal bytes, v16 121720/360448 and 7302/8192, and v17 121653/360448 and 7302/8192. These counts include padding and do not establish equivalence, actual updater selection, or flash contents. The earlier uniform +0x20000 comparison remains valid as a separate measurement but does not represent the predicted final 0x2000-byte slice.

## HIGHROM reset vector and conditional LOWROM handoff

VERIFIED byte-level layout for HIGHROM SHA-256 `24af68a2df6828fab9734910a776e1fbab2add7ecf2ef44eb17bf3377e36212a` (512 KiB): the reset-vector slot at file offset `0x7fff0` begins `EA A0 3F 00 FC`, a 16-bit far jump to `FC00:3FA0`, linear address `0xFFFA0`. At the corresponding low-memory location, LOWROM SHA-256 `b06839f9a05987f46fd32c8d8d584659926bfcbefc86d682a0966de18e8e32ca`, mapped C0000-FFFFF per the capture convention, file offset `0x3FFA0` contains `EA D9 04 00 F0`, a far jump to `F000:04D9` (LOWROM file offset `0x304D9`). This is a conditional cross-file reset-path reconstruction only: the HIGHROM and LOWROM collection times and relationship are not proven. In the HIGHROM image, bytes at offset `0x7FFA0` are a different high-window alias, and are not the bytes at the low linear destination `0xFFFA0`.

The candidate startup bytes at F000:04D9 then execute privileged/system operations: disable interrupts; write PCI configuration address `0x80003840` to port `0xCF8`; access port `0xCFFF`; clear bit 0 at port `0x92`; run a bounded delay loop; select RTC/CMOS index `0x8F` through port `0x70`, read port `0x71`, then select index `0x8F` again and write zero to port `0x71`. A later branch can write `06h` to port `0x71`, mask both PICs via ports `0x21`/`0xA1`, write `03h` to port `0x92`, then halt. Other observed branches read port `0x92`, write `02h`, and set PE before a far jump into selector `0x48`. These are direct instruction observations; register/configuration meanings, hardware effects, boot conditions and whether these separately captured bytes represent one running image remain unverified. This startup code includes a CMOS-port write, so the passive-read requirement cannot be inferred from an analysis of the ROM. No captured code was executed.

`tools/firmware-analyzer/inspect_reset_vector.py firmware/original/HIGHROM.BIN firmware/original/LOWROM.BIN` reproduces the reset far pointer and checks whether its low address lands within the LOWROM capture, then parses one far jump there. It deliberately reports `capture_relationship_proven: false`; the tool does not disassemble subsequent code or prove runtime mapping. Tests use synthetic images, and this analysis remains offline.

## Measured homogeneous runs and uniform blocks

`tools/firmware-analyzer/firmware_layout.py` reports contiguous runs of `00h`/`FFh` at least 0x100 bytes long and uniform blocks at 4 KiB alignment. For HIGHROM (SHA-256 `24af68a2df6828fab9734910a776e1fbab2add7ecf2ef44eb17bf3377e36212a`), this finds 23 runs totaling 161,470 bytes and 28 uniform 4 KiB blocks. The largest runs are `0x006186-0x00F7F1` (zero, length 0x966b), `0x03526D-0x03FEE4` (FF, 0xac77), `0x072000-0x077FEF` (FF, 0x5fef), `0x06C020-0x06FFFF` (FF, 0x3fdf), and `0x070000-0x072000` (zero, 0x2000). Ends are exclusive.

Each supplied decoded vendor image v15/v16/v17 is 368,640 bytes; this same scan finds 12 runs per image totaling respectively 111,005, 110,989 and 110,900 bytes, and 21 uniform 4 KiB blocks per image. The shared vendor uniform-block offsets are `0x16000-0x1EFFF` (FF), `0x4C000-0x4FFFF` (FF), `0x50000-0x51FFF` (zero), `0x52000-0x56FFF` (FF), and `0x59000-0x59FFF` (FF). HIGHROM has corresponding uniform blocks at each offset plus `0x20000`. This is a measured byte-pattern alignment, not proof that these are unused padding or that the updater maps every block this way. In particular, uniform blocks may contain reserved tables, erased flash, unused space, or other data; naming them padding would exceed the evidence. The run total depends on the explicit 0x100 minimum threshold and is not an estimate of semantically unused bytes.

Reproduce with `python tools/firmware-analyzer/firmware_layout.py <image>`; run each of `firmware/original/HIGHROM.BIN` and `firmware/vendor/v15.bin`, `v16.bin`, `v17.bin`. The report includes each input SHA-256. Synthetic unit tests cover boundaries, fill values and block size. Existing reset-vector observations remain in this document; this scan does not extend their cross-capture provenance.

## Per-slice comparison of conditional selector-0 payload mapping

Added `tools/firmware-analyzer/compare_selected_slices.py`, which combines the existing stage-table/header parser with byte-count comparisons for each selected decoded-payload slice. Under the supplied COM headers' mask `0x2fc` and assumed selector 0, v15/v16 with stage 4.24 and v17 with stage 4.29 select seven slices totaling 368,640 bytes. The output treats each record's composite offset as a candidate HIGHROM file offset only; this assumption is based on the updater's separately traced conditional high-window arithmetic, not proof of live mapping or flash identity.

| Composite / candidate HIGHROM offset | Length | v15 equal bytes | v16 equal bytes | v17 equal bytes |
| ---: | ---: | ---: | ---: | ---: |
| 0x20000 | 0x10000 | 3,215 | 3,210 | 3,166 |
| 0x30000 | 0x10000 | 49,676 | 49,676 | 49,676 |
| 0x40000 | 0x10000 | 12,720 | 12,723 | 12,721 |
| 0x50000 | 0x10000 | 2,965 | 2,965 | 2,944 |
| 0x60000 | 0x10000 | 20,380 | 20,380 | 20,380 |
| 0x70000 | 0x08000 | 32,766 | 32,766 | 32,766 |
| 0x7A000 | 0x02000 | 7,302 | 7,302 | 7,302 |
| **Total** | **0x5A000** | **129,024** | **129,022** | **128,955** |

The first six ranges total 121,722, 121,720 and 121,653 equal bytes, respectively; the final 0x2000-byte slice adds 7,302 for each. These counts describe byte equality at the assumed offsets and include any fill bytes. They establish neither a region's function nor updater selection at runtime. Existing `v15-highrom-256.json` aligned-block results use a different comparison method and must not be conflated with these per-slice counts. The decoded vendor inputs are not asserted to be complete physical images, and HIGHROM remains a BIOS-mediated capture.

Reproduce the v15 run with `python tools/firmware-analyzer/compare_selected_slices.py firmware/unpacked/chgbiosa-424-stage1.bin 32000V15/biofc73t.com firmware/vendor/v15.bin firmware/original/HIGHROM.BIN --selector 0`; substitute v16 paths for v16 and stage 4.29 / v17 paths for v17. Machine reports are in ignored `exports/comparisons/*-selected-slices.json`. Synthetic tests exercise per-slice counts and bounds; the prior table-parser tests cover actual input selection arithmetic. No firmware code was executed.


## Option ROMs and vendor v15/v16/v17 block diffs

- **VERIFIED, Option ROMs (`tools/firmware-analyzer/option_rom_scan.py`):**
  - `HIGHROM.BIN` contains two checksum-valid PCI Option ROMs:
    - `0x10000` (`59,392` B, `8086:1229` Intel PXE/LAN, SHA-256 `f4ca9ce4faf08a413f03634ab21d07ecb83f6f4e69a6bca7fdf131fc0d9695b7`) — outside the vendor `+0x20000` update window.
    - `0x60000` (`49,152` B, `1023:8820` Trident VGA, SHA-256 `1193739aa6cbe019f3654d02ccf67ac65b98e725ecfe789d5b3afee6bc8b2869`).
  - `v17.bin` contains one checksum-valid PCI Option ROM at `0x40000` (`49,152` B, `1023:8820` Trident VGA, SHA-256 `1e64674017c358730784d6533ccac6bb4fdbc9ff2e9c143ff34fe67e1f1d74fe`), distinct from `HIGHROM.BIN`.
- **VERIFIED, vendor byte/block diffs (`tools/firmware-analyzer/vendor_diff.py`):**
  - `v15.bin` -> `v16.bin`: `8,068` changed bytes across `19` 4 KiB blocks.
  - `v16.bin` -> `v17.bin`: `52,488` changed bytes across `44` 4 KiB blocks.


## 512 KiB region map and 64 KiB bank checksums (`HIGHROM.BIN`)

- **VERIFIED, region map (`tools/firmware-analyzer/region_map.py`):**
  - `0x10000..0x1e800` (`59,392` B): `option_rom_8086_1229` (checksum valid)
  - `0x30030..0x3522d` (`20,989` B): `acpi_tables` (`BOOT`, `FACP`, `DBGP`, `DSDT`)
  - `0x60000..0x6c000` (`49,152` B): `option_rom_1023_8820` (checksum valid)
  - `0x7fff0..0x80000` (`16` B): `reset_vector_slot`
- **VERIFIED, 64 KiB bank checksums (`tools/firmware-analyzer/firmware_checksums.py`):**
  - Five 64 KiB banks in `HIGHROM.BIN` (`0x20000`, `0x30000`, `0x40000`,
    `0x50000`, `0x60000`) have 8-bit additive checksum `0x00`; total 512 KiB
    8-bit sum is `0x48`; `32` OEM/version string matches found.
