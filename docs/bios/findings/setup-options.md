# BIOS setup string candidates

This is a preliminary raw-string inventory, not a verified setup-option map. The reproducible extractor is `tools/firmware-analyzer/setup_strings.py`; its machine-readable output is `docs/findings/setup-string-candidates.json`.

The scan covers HIGHROM coordinates `0x200de-0x20a80` (end exclusive). For each vendor image it uses an explicit `0x20020` comparison base, so the examined file range is `0x00be-0x0a60`. Each of HIGHROM, v15, v16 and v17 produced 51 matching printable strings under the documented keyword filter. For every returned candidate, `comparison_coordinate` equals the HIGHROM coordinate and the vendor file offset is 0x20020 lower. Inputs are identified by SHA-256 in the JSON. This establishes repeated string bytes and a coordinate relationship only; it does not prove that the strings are referenced by setup code or that the vendor images share the same menu behavior as the Dynabook.

Examples in HIGHROM include section-like text `MEMORY`, `DISPLAY`, `PASSWORD`, `PERIPHERAL`, `BATTERY`, `OTHERS`, `BOOT PRIORITY`, `CONFIGURATION`, `I/O PORTS`, `PCI BUS`, `LEGACY EMULATION`, `PC CARD`, `DRIVES I/O` and `PCI LAN`; visible labels include `Display`, `Power`, `Battery`, `Password`, `Boot`, `Resume`, `CPU Cache`, `Level 2 Cache`, `Dynamic CPU Frequency Mode`, `Wake-up on LAN`, `USB KB/Mouse`, `USB-FDD`, `PC Card Controller`, `PCIC Compatible`, `CardBus/16-bit`, `Cooling Method` and `Processing Speed`. The region also contains `SYSTEM SETUP (1/2)`, `ACPI BIOS version =`, keyboard help text and confirmation/error messages. Some words are split across printable runs (`BOO$T PRIORITY`, `D$RIVES I/O`) or are fragments (`Not Used`, `Always`, `Battery Optimized`); do not treat each string as a complete option descriptor.

The JSON includes the requested inventory fields for each candidate: referencing functions, storage location, possible values, default, visibility and hardware dependencies. Those fields are empty or null because no string references, setup-variable accesses, defaults or visibility predicates have been traced. Confidence is `HYPOTHESIS` for every row. These strings may also support boot-agent, diagnostics, or other UI code. No candidate should be called a working, hidden, or unlockable option on string evidence alone.

Reproduce:

```powershell
python tools/firmware-analyzer/setup_strings.py firmware/original/HIGHROM.BIN firmware/vendor/v15.bin firmware/vendor/v16.bin firmware/vendor/v17.bin --start 0x200de --end 0x20a80 --base-offsets 0 0x20020 0x20020 0x20020
```

Limitations: scan is ASCII only and keyword-filtered; it can miss UTF-16 strings and strings outside the chosen window. No Ghidra cross-references or setup storage were established in this pass. HIGHROM remains a BIOS-mediated capture, not verified physical flash content.


## Candidate 16-bit pointer/reference scan (`HIGHROM.BIN` `0x20000..0x30000`)

`tools/firmware-analyzer/setup_xrefs.py` scans a bounded firmware window for
16-bit little-endian occurrences of each candidate string's low 16-bit offset
(`file_offset & 0xffff`), excluding the string's own offset.

Reproduce:

```powershell
python tools/firmware-analyzer/setup_xrefs.py firmware/original/HIGHROM.BIN docs/findings/setup-string-candidates.json --start 0x20000 --end 0x30000
```

- **VERIFIED, candidate pointer hits:** 43 of the 51 setup-string candidates
  produce 16-bit little-endian offset hits inside `HIGHROM.BIN`
  `0x20000..0x30000`, including clusters immediately following the string
  window at `0x20b82..0x2105e` (e.g. `$DISPLAY` `0x0106` at `0x20b82`/`0x20c12`/`0x20eda`,
  `$PASSWORD` `0x010f` at `0x20d3d`/`0x20d51`/`0x20ec5`, `BOO$T PRIORITY` `0x0136`
  at `0x20ee8`, `$PC CARD` `0x0179` at `0x21050`, and `PCI $LAN` `0x018e` at
  `0x2105e`).
- **Limits:** a 16-bit byte match is a candidate pointer or immediate operand,
  not proof of a verified code reference, setup descriptor layout, CMOS storage,
  default value, or visibility predicate.


## Candidate setup descriptor and pointer-table structure (`0x20b80..0x20f20`)

Hex inspection of `HIGHROM.BIN` at `0x20b80..0x20be0` and `0x20ec0..0x20f20`
reveals structured records immediately following the setup string table:

- **VERIFIED, 5-byte option-value tuples (`0x20b87..0x20ba9`):**
  - Preceded by `b1 20 06 01 ff ff 07` (containing `0x0106` = `$DISPLAY`),
    seven consecutive 5-byte entries appear with tag `0x41`, a 16-bit string
    offset (`0x0718`, `0x071f`, `0x0724`, `0x0729`, `0x072e`, `0x0733`,
    `0x0738`), and a 16-bit bitmask (`0x0004`, `0x0008`, `0x0010`, `0x0020`,
    `0x0040`, `0x0080`, `0x0200`).
  - A second block at `0x20bbb..0x20bdd` repeats the same `0x41 <off16> <mask16>`
    5-byte format (`0x02cb` with `0x0001`, `0x0729` with `0x0020`, `0x0733`
    with `0x0080`, `0x0738` with `0x0200`, `0x073d` with `0x0800`, `0x0742`
    with `0x2000`, `0x0747` with `0x8000`).
- **VERIFIED, 16-bit descriptor pointer table (`0x20f06..0x20f1f`):**
  - Contains 16-bit little-endian offsets `0x0acd`, `0x0ad8`, `0x0ae7`, `0x0b06`,
    `0x0b20`, `0x0b3a`, `0x0b77`, `0x0baa`, `0x0be1`, `0x0c00`, `0x0c21`,
    `0x0c3b`, `0x0c57`, `0x0c66`, pointing directly into the descriptor
    records at `0x20acd..0x20c66`.
- **Limits:** these are static byte structures; the setup-engine code that
  interprets `0x41` tuples, the CMOS/NVRAM storage mapping, defaults, and
  visibility predicates remain unverified.


## Full `0x20a80..0x21100` `0x41` option-value tuple inventory

Reproduce with:

```powershell
python tools/firmware-analyzer/setup_descriptors.py firmware/original/HIGHROM.BIN --scan-start 0x20a80 --scan-end 0x21100
```

- **VERIFIED:** `setup_descriptors.py` resolves `26` `0x41 <off16> <mask16>`
  option-value tuples across `HIGHROM.BIN` `0x20a80..0x21100`, including
  `High`, `Enabled`, `01Min.`, `Semi-Bright`, `Performance`, `Battery Optimized`,
  `Standard IDE`, `Simultaneous`, `Resume`, `Always High`, `Always Low`, and
  `Undefined`.
