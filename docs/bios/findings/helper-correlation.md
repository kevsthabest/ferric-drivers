# Updater helper correlation and platform-gated dispatch

## Scope

`tools/firmware-analyzer/helper_correlation.py` performs bounded, read-only
Capstone x86-16 analysis over decoded stage slices. It inventories direct near
calls, static-memory indirect calls (`CALL word ptr [imm16]`), immediately
preceding `PUSH imm` / `MOV AL, imm` argument hints, and simple state-variable
dispatch comparisons (`MOV AL/AX, [imm16]` followed by `CMP`/`TEST` and
`JE`/`JNE`). It does not execute code, prove runtime invariants, or infer
chipset hardware behavior beyond the static instruction bytes.

Inputs (private, Git-ignored):

- v4.24 decoded stage (`firmware/unpacked/chgbiosa-424-stage1.bin`): SHA-256
  `27108af01db57a9f57e4b14373773c031d2713a3f0de4858d24c8ecc105e0e66`
- v4.29 decoded stage (`firmware/unpacked/chgbiosa-429-stage1.bin`): SHA-256
  `bdef887af7922bcd185530656f30e9aabe00c9d487444c4515be2f8c0bb96b67`

## Reproduction

```powershell
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x1dc5 --size 0x47
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x264c --size 0x79
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x296c --size 0x47
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x29b3 --size 0x41
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x3868 --size 0x6c
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x3566 --size 0x98
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x30ac --size 0x55

python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x29b7 --size 0x6d
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x352d --size 0x9d
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x38aa --size 0x64
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x40eb --size 0x25
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x3f1b --size 0x28
python tools/firmware-analyzer/helper_correlation.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x3be8 --size 0x25
```

## Results

### 1. Outer update/verify caller sequences

- **VERIFIED, v4.24 `0x1dc5..0x1e0b`:** invokes `0x3566`, `0x30ac`, `0x296c`,
  `0x3868`, then `cli`, `0x1936`, `0x18dc`, `0x194a`, followed by the
  carry-checked sequence `0x204d` (erase/command), `0x23bc` (blank check),
  `0x2463` (write), `0x18e2`, and `0x264c` (table-driven readback comparison).
  Both success (`0x1dfb`) and error (`0x1e01`) paths call `0x38d4`. Neither
  exit path calls `0x29b3` or restores the `0x3566` PCI bit modification.
- **VERIFIED, v4.29 `0x29b7..0x2a23`:** invokes `cli`, `0x2d41` (`AL=0x9e`),
  `0x3eea` (`push 0`), `0x3f1b` (`push 0`), `0x3be8`, `0x38aa` (`push 0`),
  `0x40eb` (`push 1`), `0x216f`, `0x21e5`, followed by the carry-checked
  sequence `0x2e24`, `0x3206`, `0x32d1`, `0x2175`, and `0x352d` (table-driven
  readback comparison). Both success (`0x29fa`) and error (`0x2a0c`) paths call
  `0x40eb` (`push 0`), `0x2d41` (`AL=0x9f`), and `0x2d41` (`AL=0xec`). Neither
  exit path calls `0x3f1b` with `push 1` or `0x38aa` with a nonzero argument.

### 2. Platform-gated helper behavior for the ALi classifier candidate

Earlier offline PCI classification (`updater-stub.md`) showed that captured IDs
`10b9:1644` and `10b9:1533` match conditional classifier branches setting
`DS:0f81 = 5` / `DS:0f80 = 8` in v4.24 and `DS:1693 = 0x80` / `DS:1692 = 0x0b`
in v4.29. Correlating those candidate state values against the helpers called
by the outer update/verify routines shows:

- **VERIFIED, port `0x1882` helpers are not taken on the ALi branch:**
  - v4.24 `0x296c` and `0x29b3` dispatch only on `DS:0f81 == 1` (PCI `0x4e`)
    and `DS:0f81 == 0` (`DX = 0x1882`); for `DS:0f81 == 5`, both jump directly
    to their epilogue (`0x29ac` / `0x29ed`) as no-ops.
  - v4.29 `0x38aa` dispatches only on `DS:1693 == 0x20` (PCI `0x4e`) and
    `DS:1693 == 0x10` (`DX = 0x1882`); for `DS:1693 == 0x80`, it jumps directly
    to `0x3904` as a no-op.
- **VERIFIED, SuperIO/GPIO helpers are not taken on the ALi branch:**
  - v4.24 `0x3868` and `0x38d4` dispatch only on `DS:0f81` in `{0, 2, 3, 4}`;
    for `DS:0f81 == 5`, both are no-ops.
  - v4.29 `0x40eb` dispatches only on `(DS:1693 & 0x40) != 0` or
    `DS:1693 == 0x10`; for `DS:1693 == 0x80`, it is a no-op.
- **VERIFIED, active ALi-branch PCI bit clear in both versions:**
  - In v4.24, the `10b9:1533` classifier calls `0x4075`, which scans bus 0
    devices `0..31` for `0x710110b9` (`10b9:7101`) and stores its PCI config
    address in `dword ptr [0x8fb]`. Helper `0x3566` dispatches `DS:0f81 == 5`
    to `0x35a9`, which reads PCI dword `[0x8fb] | 0x77` via `0x3b3f`, clears
    bit 27 (`and eax, 0xf7ffffff`, corresponding to byte offset `0x77` bit 3),
    and writes it back via `0x3b5a`.
  - In v4.29, the `10b9:1533` classifier (`0x4ad5`) calls `0x4be2`, which scans
    bus 0 devices `0..31` for `0x710110b9` and stores its PCI address in
    `dword ptr [0xad9]` (and masked word at offset `0xe0` in `[0x168b]`).
    Helper `0x3f1b` dispatches `DS:1693 == 0x80` to `0x3f8b`, which reads PCI
    byte `[0xad9]` with `bl = 0x77` via `0x46b5`, records bit 3 (`0x08`) in
    `cl`, clears bit 3 (`and al, 0xf7`) when `[bp+4] == 0`, and writes it back
    via `0x46e3`.
- **VERIFIED, version divergence in host-bridge helper (`0x30ac` vs `0x3be8`):**
  - v4.24 `0x30ac` enters unreal mode (`0x3a55`, `ES=8`, `0x3a6c`), gates on
    `0x3d96`, and dispatches `DS:0f80 == 8` to `0x3234`, which saves host PCI
    byte `0x93`, writes `(al & 3) | 0x5c`, zeroes `0x2000` dwords at
    `ES:0xa0000`, and restores byte `0x93`.
  - v4.29 `0x3be8` calls `0x4677` and dispatches only on `DS:1692` in
    `{0, 1, 2}`; for `DS:1692 == 0x0b`, it jumps to `0x3cba` as a no-op.

### 3. Table-driven readback wrappers and indirect exit call

- **VERIFIED, v4.24 `0x264c`:** calls `0x3a55`, loads `ES=8`, calls `0x3a6c`,
  iterates table entries through `0x26c5`, and on both normal (`0x26ab`) and
  error (`0x26b2`) exits performs `call word ptr [0x986]`. In the static stage
  image, `[0x986]` holds `0x2743` (selector-0 entry 4's address helper).
- **VERIFIED, v4.29 `0x352d`:** calls `0x4677` (which saves GDTR to
  `cs:[0x167f]`, loads GDT `cs:[0x16b0]`, sets `CR0.PE`, loads `ES=8`, restores
  GDTR, clears `CR0.PE`, and loads `ES=0` in real mode), iterates table entries
  through `0x35ca`, and on both normal (`0x35b0`) and error (`0x35b7`) exits
  performs `call word ptr [0xb80]`. In the static stage image, `[0xb80]` holds
  `0x364d` (selector-0 entry 4's address helper).
- **VERIFIED, exit helper behavior on the ALi branch:** both `0x2743` (v4.24)
  and `0x364d` (v4.29) perform PCI configuration writes only on the
  `DS:0f81 == 0` / `DS:1693 == 0x10` low-window branch; on the ALi high-window
  branch (`DS:0f85 == 0, DS:0f81 == 5` in v4.24; `DS:169a == 0, DS:1693 == 0x80`
  in v4.29), both helpers only set `EDI = 0xfffc0000` without PCI I/O.

## Interpretation and limits

- Correlating the helpers narrows the static ALi-branch chipset mutations in
  the outer update path to the `10b9:7101` PCI offset `0x77` bit-3 clear (both
  versions) and v4.24's conditional `0x30ac` host-bridge byte `0x93` sequence,
  plus v4.29's `0x2d41` / `0x3eea` port helpers. The previously traced port
  `0x1882` sequences belong to a different chipset classifier branch
  (`DS:0f81 == 0` / `DS:1693 == 0x10`), not the ALi branch.
- **Unresolved:** the hardware meaning of `10b9:7101` PCI offset `0x77` bit 3,
  whether clearing it is required for flash writes only or also affects reads,
  whether any other caller restores it, the runtime values of `[0x1689]`,
  `[0x168b]`, `[0x196f]`, `DS:0f85`/`DS:169a`, and whether the target Dynabook
  takes these branches at runtime.
- No updater code was executed and no hardware I/O occurred.
