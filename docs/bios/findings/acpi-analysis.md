# ACPI capture analysis

## Sources and method

- Input: `firmware/original/ACPIHI.BIN`, 65,536 bytes, SHA-256 `8644868ce2c27c76c754e9744146a92010b8843b009d295f4ac0a24a3d44042d`.
- Extractor: `tools/firmware-analyzer/acpi_tables.py`; it scans standard ACPI headers, validates length bounds and the 8-bit table checksum, and emits exact table offsets, hashes and candidate pointers. Run with `python tools/firmware-analyzer/acpi_tables.py firmware/original/ACPIHI.BIN --base 0x0eff0000 --output-dir firmware/unpacked/acpi`.
- Inventory: `docs/findings/acpi-table-inventory.json`. Extracted binaries and ASL are generated private artifacts under ignored `firmware/unpacked/acpi/`.
- The physical base `0x0eff0000` is an analyst assumption used to resolve embedded addresses; capture provenance does not independently establish this base or that the bytes were live runtime memory.
- iASL: ACPICA Windows package `iasl-win-20251212.zip`, downloaded from the official [ACPICA releases](https://github.com/open-acpica/acpica/releases). ZIP SHA-256 `2efbd009461929b46c87b4ce39c6b0f72cb0b14d9927b9315a84d2684479e8d3`. Local executable: `tools/acpica/iasl.exe` (ignored). `iasl -v` reports ASL+ Optimizing Compiler/Disassembler version `20251212`. The newer 20260930 release page says its bundled static binaries are Linux-only, so the Windows package used here is 20251212.

## Verified table inventory

All five recognized tables are fully contained in the capture and have valid checksums:

| Signature | File offset | Length | Revision | SHA-256 |
|---|---:|---:|---:|---|
| RSDT | `0x0000` | `0x2c` | 1 | `5a83275a51c4bfc1483a8154776f266b4ef18d08093d0e83501849a652983255` |
| BOOT | `0x0030` | `0x28` | 1 | `39961d1e8083f51b1753532207ee6bc67d4c0170cd6cf6cd8c0a6e6280a426a2` |
| FACP | `0x0058` | `0x84` | 2 | `1c2d99810feb5ee7736ad224546f7186a18337feac51d74310764aa9f6ec294d` |
| DBGP | `0x00dc` | `0x34` | 1 | `d46518d67c20463c4f32c62aa97079ca2abd2aa444aec818accef1ebb948a82d` |
| DSDT | `0x0110` | `0x511d` | 1 | `f1ff0461d9bcee3ba58ca7cdec09e98e05f4cb5ae88c99052ec4929d1375890a` |

Under the candidate base, RSDT entries resolve to the captured FACP and DBGP addresses; FACP's 32-bit DSDT pointer resolves to the captured DSDT. The RSDT declares two entries and does not reference BOOT. A dword immediately after the RSDT length contains the candidate BOOT address, but that is outside the declared RSDT and is not treated as a root entry. No `RSD PTR ` signature was found in this capture. FACP's FACS pointer is `0x000eee00`, which does not map to any extracted table in this window; this does not establish whether a FACS existed elsewhere.

## DSDT decompilation

Command: from `firmware/unpacked/acpi`, run `D:\bios\tools\acpica\iasl.exe -d DSDT-00110.bin`. iASL reports a valid ACPI table and “Disassembly completed” with no warnings/errors. It writes `DSDT-00110.dsl` (138,485 bytes) alongside the input. Header: `DSDT`, revision 1, OEM ID `TOSHIB`, OEM table ID `2000M`, OEM revision `0x20020411`.

The generated ASL contains 134 methods and 56 devices. Visible areas include processor performance (`_PCT`, `_PSS`, `_PPC`), PCI routing (`_PRT` and link devices), IDE timing/device methods, USB PCI-config scopes, lid status, two battery devices with `_BIF`/`_BST`, AC adapter `_PSR`, and thermal methods (`_TMP`, `_AC0`, `_PSV`, `_CRT`). OperationRegions include system memory at `0xEE800` length `0x1800`, PCI configuration spaces, SystemIO port `0xB1`, and a dynamic SystemMemory VROM region. These are descriptions in AML; no method was evaluated and no device/register behavior was tested.

## Confidence and open work

- **VERIFIED:** table boundaries/checksums/hash values, internal pointer arithmetic under the stated base assumption, and successful iASL parse/decompilation.
- **INFERRED:** the candidate physical base from the repeated embedded pointers; provenance and live mapping remain unverified.
- **Not available:** independent live capture provenance and matching original/vendor firmware ACPI tables for comparison. This capture alone cannot establish board revision, current register behavior, EC implementation, thermal safety, or method execution effects.
- Next ACPI work: locate an independent live ACPI dump or firmware-contained tables with provenance, compare exact table hashes/contents, and trace selected AML methods and operation regions without executing hardware-affecting methods.

## Original (`HIGHROM.BIN` / `ACPIHI.BIN`) vs. Vendor (`v15.bin`–`v17.bin`) comparison

Reproduce with:

```powershell
python tools/firmware-analyzer/acpi_tables.py firmware/original/ACPIHI.BIN
python tools/firmware-analyzer/acpi_tables.py firmware/original/HIGHROM.BIN
python tools/firmware-analyzer/acpi_tables.py firmware/vendor/v15.bin
python tools/firmware-analyzer/acpi_tables.py firmware/vendor/v16.bin
python tools/firmware-analyzer/acpi_tables.py firmware/vendor/v17.bin
.\tools\acpica\iasl.exe -d firmware/unpacked/acpi-v17/DSDT-10110.bin
```

- **VERIFIED, `ACPIHI.BIN` vs `HIGHROM.BIN`:**
  - `BOOT` (40 bytes, SHA-256 `39961d1e8083f51b1753532207ee6bc67d4c0170cd6cf6cd8c0a6e6280a426a2`) and `DBGP` (52 bytes, SHA-256 `d46518d67c20463c4f32c62aa97079ca2abd2aa444aec818accef1ebb948a82d`) are **byte-identical** between `ACPIHI.BIN` and `HIGHROM.BIN` (at `0x30030` and `0x300dc`).
  - `DSDT` (20,765 bytes, `oem_table_id` `"2000M   "`, SHA-256 `f1ff0461d9bcee3ba58ca7cdec09e98e05f4cb5ae88c99052ec4929d1375890a`) is **byte-identical** between `ACPIHI.BIN` (offset `0x110`) and `HIGHROM.BIN` (offset `0x30110`).
  - `FACP` (132 bytes) differs only by runtime relocation: `ACPIHI.BIN` (`1c2d9981...`) has `facs_address = 0xeee00` and `dsdt_address = 0x0eff0110`, whereas `HIGHROM.BIN` (`eb8ab973...`) has unpatched template offsets `facs_address = 0x522d` and `dsdt_address = 0x110`.
- **VERIFIED, vendor `v15.bin` / `v16.bin` / `v17.bin`:**
  - All three vendor payloads contain identical ACPI tables starting at offset `0x10000` (corresponding to `0x30000` in `HIGHROM.BIN` under the `+0x20000` displacement): `RSDT` (48 bytes, 3 entries), `BOOT` (40 bytes), `FACP` (132 bytes), `DBGP` (52 bytes), and `DSDT` (20,899 bytes).
  - `BOOT` and `DBGP` are **byte-identical** to `ACPIHI.BIN` and `HIGHROM.BIN`.
  - Vendor `DSDT` (`oem_table_id` `"2000    "`, SHA-256 `f8a1c46da9251dfc9e84c860e69a027bf585c1dadc3de545843f480018a527aa`, decompiled to ignored `firmware/unpacked/acpi-v17/DSDT-10110.dsl`) is **134 bytes larger** than the Dynabook `"2000M   "` DSDT and differs in content, confirming that vendor Portégé 2000 ACPI tables must not be treated as interchangeable with the Dynabook SS 2000M.


## Structural ASL diff (`DSDT-00110.dsl` vs. `DSDT-10110.dsl`)

Reproduce with:

```powershell
python tools/firmware-analyzer/acpi_dsl_diff.py firmware/unpacked/acpi/DSDT-00110.dsl firmware/unpacked/acpi-v17/DSDT-10110.dsl
```

- **VERIFIED:** both DSDTs share all 9 `OperationRegion` declarations and all
  73 `Method` names.
- **VERIFIED, Device differences:** Dynabook `"2000M   "` (`49` devices) has
  `VIY1` absent from Portégé `"2000    "`, whereas Portégé `"2000    "` (`50`
  devices) has `FIR` and `MPC0` absent from Dynabook `"2000M   "`.
- **VERIFIED, line diff:** `+110` / `-85` lines in unified diff.


## OperationRegion and Toshiba HCI/SMI inventory (`DSDT-00110.dsl`)

Reproduce with:

```powershell
python tools/firmware-analyzer/acpi_ec_inventory.py firmware/unpacked/acpi/DSDT-00110.dsl
```

- **VERIFIED:** `DSDT-00110.dsl` declares `9` `OperationRegion`s and `73`
  `Method`s, with **no** `EmbeddedControl` OperationRegion:
  - `SRAM` (`SystemMemory`, `0x000EE800`, length `0x1800`)
  - `SRG1` (`SystemIO`, `0xB1`, length `0x01`) — Toshiba SMI/HCI command port
  - `M153`, `IDEC`, `USP1`, `USP2`, `USP3`, `PLAN` (`PCI_Config`, `0x00`, `0xFF`)
  - `VROM` (`SystemMemory`, dynamic `Local0`/`Local1`)
  - Notable Toshiba OEM methods: `GHCI`, `INFO`.


## Toshiba `GHCI` / `INFO` method extraction (`DSDT-00110.dsl`)

- **VERIFIED (`tools/firmware-analyzer/acpi_method_extract.py`):**
  - `INFO` spans lines `2720..2730`; `GHCI` (`Method (GHCI, 6, Serialized)`)
    spans lines `2732..2769`, masking `REAX & 0xFF00 == 0xFE00` and
    dispatching on `R_BX` (`0xC000`, `0xC800`, etc.) to `G000(...)`.


## Toshiba `G000` / `G800` / `G801` HCI sub-methods (`DSDT-00110.dsl`)

- **VERIFIED (`tools/firmware-analyzer/acpi_method_extract.py`):**
  - `G000` (lines `2786..2895`), `G800` (lines `2897..2911`), and `G801`
    (lines `2913..2967`) implement the `GHCI` `R_BX` dispatch targets
    (`0xc000`, `0xc800`, `0xc801`), unpacking `Arg2..Arg5` (`RECX`, `REDX`,
    `RESI`, `REDI`) and returning a 6-element `Package (0x06)` register tuple.
