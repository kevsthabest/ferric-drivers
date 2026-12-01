# Updater CLI argument parsing and captured ALi PCI register correlation

## Scope

1. `tools/firmware-analyzer/cli_parser_inventory.py` statically inventories
   bounded x86-16 DOS PSP command-line parsers without executing updater code.
2. `tools/firmware-analyzer/pci_capture.py` now also reports captured
   `10b9:7101` (bus 0, function 0) register bytes at offset `0x77` and word at
   `0xe0`, plus host-bridge (`00:00.0`) offset `0x93`, from `PCI.BIN`.

Inputs (private, Git-ignored):

- v4.24 decoded stage (`firmware/unpacked/chgbiosa-424-stage1.bin`): SHA-256
  `27108af01db57a9f57e4b14373773c031d2713a3f0de4858d24c8ecc105e0e66`
- v4.29 decoded stage (`firmware/unpacked/chgbiosa-429-stage1.bin`): SHA-256
  `bdef887af7922bcd185530656f30e9aabe00c9d487444c4515be2f8c0bb96b67`
- Hardware capture (`firmware/original/PCI.BIN`): SHA-256
  `c9659d737931143d6e399d70f168892956476c8df058a573a5c47369a957576b`

## Reproduction

```powershell
python tools/firmware-analyzer/cli_parser_inventory.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x8764 --size 0x97
python tools/firmware-analyzer/cli_parser_inventory.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x8a74 --size 0x97
python tools/firmware-analyzer/pci_capture.py firmware/original/PCI.BIN
```

## Results

### 1. Command-line argument parsing (v4.24 and v4.29)

- **VERIFIED, parser location and PSP input:** on the `BX=2` (v4.24) / `SI=2`
  (v4.29) DOS entry path, stage offset `0x000f` / `0x002c` saves incoming `DS`
  at `cs:[0x89e9]` (v4.24) / `cs:[0x8de8]` (v4.29). The command-line parser at
  v4.24 `0x8764..0x87fa` and v4.29 `0x8a74..0x8b0a` loads that saved segment
  into `ES` and scans from `SI = 0x81` (DOS PSP command tail), skipping spaces
  (`0x20`) and tabs (`0x09`) until CR (`0x0d`).
- **VERIFIED, recognized switches (`/` and `-`, uppercased with `and al, 0xdf`):**
  only four switch letters are recognized in either version:
  - `/T` or `/J`: sets mode byte `[0x8a75] = 2` (v4.24) / `[0x8e74] = 2`
    (v4.29), stores `'T'` or `'J'` at `[0x8a7e]` / `[0x8e7d]`, and clears
    `[0x89e7]` / `[0x8de6]`. Fallback logic at v4.24 `0x8517` toggles `'T'` and
    `'J'` (`xor byte ptr [0x8a7e], 0x1e`) against the `BIOXXYYT.COM` template
    at `0x8a76` (v4.29 `0x8e75`).
  - `/R`: sets `[0x89e8] = 1` (v4.24) / `[0x8de7] = 1` (v4.29), checked after
    a successful update call (`0x89c1` in v4.24, `0x8da3` in v4.29) to branch
    to the post-update reset/exit path (`0x33c4` / `0x8dcf`).
  - `/V`: sets mode byte `[0x8a75] = 3` (v4.24) / `[0x8e74] = 3` (v4.29) and
    sets `[0x89e7] = 1` / `[0x8de6] = 1`. Adjacent static filename templates
    are `VGA.ROM` (v4.24 `0x8a85`) and `VGAXXYY.BIN` (v4.29 `0x8e84`). In
    v4.24 (`0x8931`), mode 3 skips intermediate checks and jumps directly to
    `0x89b1` (`call 0x1dc5`).
  - Bare non-switch token: sets mode byte to `1` and copies the token to
    `[0x89f5]` (v4.24) / `[0x8df4]` (v4.29) with NUL and `'$'` terminators.
- **VERIFIED, no undocumented backup or read-only dump switch:** all four CLI
  modes (`0`, `1`, `2`, `3`) lead to the erase/program/verify routine (`0x1dc5`
  in v4.24, `0x29b7` in v4.29). Any mode `>= 1` skips the interactive `y/n/q`
  confirmation prompt (`0x894d` in v4.24, `0x8d5c` in v4.29). Treating `/V` as
  a read-only verify flag would be unsafe: it selects the VGA update mode and
  proceeds directly into the write path.

### 2. Captured `PCI.BIN` correlation with ALi updater branches

- **VERIFIED, `10b9:7101` present at `00:08.0` in `PCI.BIN`:**
  - Captured byte at PCI offset `0x77` is `0x08` (bit 3 is set). Both v4.24
    (`0x35a9`) and v4.29 (`0x3f8b`) specifically clear bit 3 of `10b9:7101`
    offset `0x77` before entering the erase/program/verify sequence.
  - Captured 16-bit word at PCI offset `0xe0` is `0xee00` (`0xee00 & 0xffc0 =
    0xee00`), matching the base address extraction performed by v4.29 `0x4be2`
    into `[0x168b]`.
- **VERIFIED, host bridge `10b9:1644` at `00:00.0` in `PCI.BIN`:**
  - Captured byte at PCI offset `0x93` is `0x49`, the register temporarily
    modified to `(al & 3) | 0x5c` (`0x5d`) and restored by v4.24 `0x3234`.

## Limits

- `cli_parser_inventory.py` inspects only the DOS CLI entry (`BX=2` / `SI=2`);
  the alternate entry points (`BX=0 -> 0x4144` in v4.24, `SI=0 -> 0x4cef` in
  v4.29) have not yet been traced.
- `PCI.BIN` provenance and contemporaneity with `HIGHROM.BIN` remain unproven
  (earlier capture log recorded `PCI.BIN` as skipped).
- The electrical/hardware function of `10b9:7101` offset `0x77` bit 3 (for
  example, whether it gates flash write-enable only or also affects read
  decoding) is not yet established from a primary ALi M7101 datasheet.
- No updater code was executed and no hardware I/O occurred.
