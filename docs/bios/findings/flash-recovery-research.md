# Flash and recovery research (F1F)

**Status: partial; target-board electrical and recovery qualification remains open.** This pass uses a Toshiba-authored Portégé 2000 maintenance manual, the existing static CHGBIOSA analysis, and a bounded search of the supplied source directories. The Portégé manual is related evidence, not proof of the exact Japanese Dynabook SS 2000M board configuration.

## Evidence and provenance

| Item | Evidence | Classification and limit |
| --- | --- | --- |
| Candidate chip and supply rail | The manual's Table 1-5 names `BIOS(TC58F401FT)` under `P3V`, specified as `3.30±5%`. It separately lists `B5V` and `VCC` as `5.00±5%`, without listing BIOS under either rail. | **CORROBORATED** for the Portégé manual's documented design. It does not establish the Dynabook's fitted chip, board revision, pin supply, programming voltage, or actual rail wiring. |
| Firmware service path | Appendix F says to insert a floppy containing the updated program, power on while holding F12 for BIOS update (Tab for KBC/EC), and wait for the completion beep/message and automatic power-off. It warns that interruption/failure may leave the machine unable to start. | **VERIFIED** as a documented Portégé update procedure; **INFERRED** as potentially relevant to a related Toshiba platform. This describes a controlled update path, not an emergency recovery procedure or proof that it works on the target Dynabook. |
| Firmware rewrite setup | Table 2-3 associates D-port statuses F002/F003/F005 with checking whether rewrite was requested, enabling BIOS writing/disabling write protection and setting up I/O/DRAM, then loading/executing `CHGBIOSA.EXE` and `CHGFIRMA.EXE` and transferring system-BIOS handling to IRT. | **VERIFIED** as manual descriptions of the Portégé service flow. The table does not identify electrical signals, flash sectors, exact write algorithm, or restoration behavior. |
| Boot-time integrity checks | At F000 the manual lists checksum examination of BootBlock and other flash data. | **VERIFIED** as a documented checksum step. This is not evidence of an independently bootable recovery block, a recovery image, or a recovery key sequence after corruption. |
| Physical capture interpretation | The current HIGHROM capture is 0x80000 bytes and the existing candidate map is `0xFFF80000–0xFFFFFFFF`; BIOSPROBE v0.1 obtains bytes through a BIOS-mediated INT 15h copy path. | **VERIFIED** as file size and proposed address range in project analysis, but not as a physical chip read. A memory-mapped capture does not establish chip identity or complete flash contents. See `initial-evidence.md` and `biosprobe-interface.md`. |
| Related updater analysis | `updater-stub.md` traces static CHGBIOSA identification/read/write candidates and conditional high-window addresses, while leaving the effective ES base, live chipset decode, branch selection and complete restoration unresolved. | **VERIFIED** static code observations only. No updater execution or physical access was performed. The sequence is evidence for further offline analysis, not a safe probe recipe. |

The local manual is `docs/hardware/portege_2000.pdf`, SHA-256 `10771fa87df9a772f139ad2c5e67703f797161cad032c9d9997bc33b873578ec` (1,926,224 bytes), also inventoried from `C:\Users\kevst\Downloads\portege_2000.pdf` in the private source manifest. The title page identifies Toshiba Maintenance Manual 960-333. The power table is printed page 1-14 (PDF page 26); the BIOS rewrite procedure is Appendix F, printed page F-1 (PDF page 265); the D-port flow is printed page 2-20 (PDF page 56). A copy of the manual is also available at [Portégé 2000 Maintenance Manual (960-333), power table](https://macdat.net/files/pdf/toshiba/service_manual/portege_2000.pdf#page=26), [Appendix F](https://macdat.net/files/pdf/toshiba/service_manual/portege_2000.pdf#page=265), and [D-port status table](https://macdat.net/files/pdf/toshiba/service_manual/portege_2000.pdf#page=56).

## Voltage discrepancy

The service manual does **not** support a blanket 5 V supply claim for the BIOS device: its table assigns the named TC58F401FT BIOS load to P3V at 3.30 V ±5%, while the 5 V rails list other loads. This resolves what that manual says about its own power-distribution table, but not whether the target Dynabook uses the same component or board design, nor what the flash's permitted supply/programming conditions are.

An indexed secondary datasheet archive exposes OCR snippets for a Toshiba `TC58F400F/FT` and `TC58F401F/FT` 4-Mbit family datasheet, including `524,288 × 8` / `262,144 × 16` organizations. The original datasheet itself was not obtained and checked in this pass; this is only a search lead, not an accepted electrical or geometry source. Do not transfer specifications from similarly named `TC58FVT`, `TC58FVB`, or other variants. The exact device datasheet and target-board evidence are needed to resolve the apparent 3.3 V board-table versus device-rating question.

## Recovery and floppy-drive conclusion

Appendix F documents use of a floppy containing an updated program and an F12 startup path for BIOS rewrite. It documents Tab for KBC/EC rewrite separately. The manual's diagnostics section describes a three-mode USB FDD, and Appendix F's generic “floppy drive” wording is consistent with Toshiba's service workflow; however, it does not say that a genuine USB floppy is mandatory, prove compatibility with emulated USB floppy devices, or describe recovery after BootBlock or main-flash corruption. The observed F000 checksum checks alone do not establish a crisis-recovery loader. Therefore the answers to “is a USB floppy required?” and “can another medium recover the target?” remain **unverified**.

## Open qualification items

- Confirm the Dynabook DS75P/2 motherboard revision and physically fitted flash marking from authoritative board-specific documentation or an already authorized, passive observation.
- Obtain the Toshiba primary datasheet for the exact `TC58F401FT` package/suffix; verify VCC/VPP, read/program conditions, bus width/organization, command set, sector map, timing and protection behavior.
- Find target-board schematic or authoritative chipset documentation for ROM decode, byte/word mode straps, write-protect routing, and any EC/KBC or GPIO gates.
- Establish whether the F12 update path, media format and recovery payload apply to this Dynabook BIOS revision; locate a documented recovery procedure for a failed or corrupt BIOS, if one exists.
- Compare the manual procedure with statically traced updater paths and identify all read/verify, erase/program, checksum and error-cleanup routines without executing them.
- Do not infer safe external-programmer voltage, in-circuit access, or recovery feasibility until the device and board are confirmed.

## Reproduction

Using Poppler Windows 26.09.0 (`oschwartz10612.Poppler`, installed in user scope with `winget install --exact --id oschwartz10612.Poppler --scope user --accept-source-agreements --accept-package-agreements`):

```powershell
$Poppler = 'C:\Users\kevst\AppData\Local\Microsoft\WinGet\Packages\oschwartz10612.Poppler_Microsoft.Winget.Source_8wekyb3d8bbwe\poppler-26.09.0\Library\bin'
& (Join-Path $Poppler 'pdfinfo.exe') 'D:\bios\docs\hardware\portege_2000.pdf'
& (Join-Path $Poppler 'pdftotext.exe') -f 26 -l 26 -layout 'D:\bios\docs\hardware\portege_2000.pdf' -
& (Join-Path $Poppler 'pdftotext.exe') -f 56 -l 56 -layout 'D:\bios\docs\hardware\portege_2000.pdf' -
& (Join-Path $Poppler 'pdftotext.exe') -f 265 -l 265 -layout 'D:\bios\docs\hardware\portege_2000.pdf' -
```

The text was checked against a rendered image of PDF page 26. Poppler reports missing font substitutions for the manual, but the power-table labels and values are legible in both extracted text and rendered page. No source binary was modified, no updater was run, and no hardware was accessed.
