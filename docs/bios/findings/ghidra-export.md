# Ghidra export coverage

The headless export now includes references originating at defined data addresses (`data_references.tsv`) and a byte-scan candidate inventory of printable ASCII and UTF-16LE strings in initialized memory blocks (`raw_strings.tsv`). The existing `references.tsv` remains instruction-origin references; `strings.tsv` remains strings already defined by Ghidra. Raw strings are candidates and may include incidental printable runs; they do not imply xrefs, code/data classification, or setup functionality.

The structural validator requires all six TSV inventories, exact headers, row counts against `complete.txt`, nonblank fields, unique addresses for identity tables, valid SHA-256 metadata, nonnegative counts, decompilation success/failure arithmetic, and pseudocode when functions exist. This establishes export structure only, not semantic correctness or completeness of Ghidra's analysis.

## Reproduction

Commands run from `D:\bios`:

```powershell
.\tools\ghidra.ps1 -Action Export -Project Updater424 -Program chgbiosa.exe
.\tools\ghidra.ps1 -Action Export -Project Stage424Segment -Program chgbiosa-424-stage1.bin
.\tools\ghidra.ps1 -Action Export -Project Stage424Verified -Program chgbiosa-424-stage1.bin
python -m unittest discover -s tests -v
```

For updater SHA-256 `eeb478673cb30aa6b2c3d5308cf78e2257776f5805b999b34b923b71e930ead2`, language `x86:LE:16:Real Mode`, export counts are 8 functions, 189 instructions, 48 instruction references, 0 defined-data references, 0 Ghidra-defined strings, 292 raw string candidates, 8 decompilations and 0 failures. For decoded-stage SHA-256 `27108af01db57a9f57e4b14373773c031d2713a3f0de4858d24c8ecc105e0e66`, both `Stage424Segment` and `Stage424Verified` report 1 function, 8,609 instructions, 1,987 instruction references, 0 defined-data references, 0 Ghidra-defined strings, 438 raw candidates, 1 decompilation and 0 failures. All three exports passed structural validation. Generated output directories and logs are private and git-ignored under `exports/` and `logs/`.

The synthetic fixture `tests/fixtures/ghidra-data-reference.bin` and `ghidra/scripts/SeedDataReference.java` provide the positive data-reference check. The fixture's export reports 0 functions, 0 instructions, 2 defined-data references, 1 Ghidra-defined string, and 1 raw string candidate. One reference is Ghidra's interpretation of the fixture's first bytes as a pointer and one is the explicitly seeded reference to `0x00000010`; this validates the export path without making a firmware semantic claim.

The PowerShell wrapper now writes a private `<Project>.ferric-import.json` manifest only after a successful new import. A repeated `Import` or `RawImport` returns success without invoking Ghidra when the existing project has a matching source path/hash, mode, processor, and raw base address. Existing projects without a manifest, or projects whose source/provenance differs, fail closed instead of being overwritten. A manual replay test imported the synthetic fixture as `IdempotenceCheck`, repeated the same command successfully with `Import already completed with matching manifest`, and rejected a second command using `README.md` with `Project exists with different import provenance`.

The stricter validator accepted a fresh read-only export of `Updater424/chgbiosa.exe` with 8 functions, 189 instructions, 48 instruction references, 0 defined-data references, 292 raw candidates, 8 decompilations and 0 failures.

Observed limitation: the real updater and decoded-stage projects contain no defined-data source addresses producing references. The raw candidate scan covers initialized memory blocks no larger than `Integer.MAX_VALUE`; larger blocks are skipped. Stronger semantic validation and automated end-to-end wrapper tests remain open.

No firmware updater was run. The Ghidra project was opened read-only for export, and generated exports/logs remain excluded from version control.
