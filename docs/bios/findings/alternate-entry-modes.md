# Updater alternate entry modes (`BX=0` / `SI=0`)

## Scope

Static Capstone x86-16 disassembly and call-sequence correlation of the
non-CLI entry points in the decoded updater stages:

- v4.24 (`firmware/unpacked/chgbiosa-424-stage1.bin`, SHA-256
  `27108af01db57a9f57e4b14373773c031d2713a3f0de4858d24c8ecc105e0e66`):
  stage offset `0x0000` dispatches `BX=0 -> 0x000c -> 0x4144`.
- v4.29 (`firmware/unpacked/chgbiosa-429-stage1.bin`, SHA-256
  `bdef887af7922bcd185530656f30e9aabe00c9d487444c4515be2f8c0bb96b67`):
  stage offset `0x0000` dispatches `SI=0 -> 0x000c -> 0x4cef`.

## Reproduction

```powershell
python tools/firmware-analyzer/disasm16.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x4144 --size 0xd0
python tools/firmware-analyzer/disasm16.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x4cef --size 0xd7
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x4144 --size 0xd0
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x4cef --size 0xd7
```

## Results

- **VERIFIED, standalone stack/segment setup without DOS PSP or CLI parsing:**
  both `0x4144` (v4.24) and `0x4cef` (v4.29) immediately set `DS = CS`,
  `SS = 0x7000`, `SP = 0xfffe`, and do not save incoming `DS` or invoke the
  DOS PSP command-line parsers (`0x8764` / `0x8a74`).
- **VERIFIED, mode byte `0`:** both paths set `[0xf5d] = 0` (v4.24 `0x416a`) /
  `[0x1667] = 0` (v4.29 `0x4cfc`), whereas the DOS CLI paths (`0x88aa` /
  `0x8cc4`) initialize that byte to `2` and set it to `1` before calling
  `0x1dc5` / `0x29b7`.
- **VERIFIED, fixed extended-memory buffer pointers:** both paths hardcode
  `0x100000`, `0x100000`, and `0x200000` into `DS:0f65/0f69/0f71` (v4.24
  `0x41a7..0x41b9`) and `DS:166f/1673/167b` (v4.29 `0x4d5b..0x4d6d`) before
  calling `0x14e4` / `0x1c12`, `0x3bec` / `0x4e14`, and `0x3035` / `0x3b39`.
- **VERIFIED, direct update/verify and halt termination:** both paths run the
  same flash-identification (`0x1e0c` / `0x2ac4`) and erase/program/verify
  (`0x1dc5` / `0x29b7`) routines as the DOS CLI path, call the reset/exit
  helper (`0x33c4` / `0x3d52`), and terminate at `hlt` (`0x4205` in v4.24,
  `0x4dbc` in v4.29) rather than returning via DOS `INT 21h`.

## Limits

- These observations are static; the exact caller that invokes the stage with
  `BX=0` / `SI=0` (for example, a pre-boot or F12 recovery loader) and the
  internal behavior of `0x14e4` / `0x1c12` were not traced here.
- No updater code was executed and no hardware I/O occurred.
