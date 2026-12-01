# Binary comparison and layout tooling

The F1A binary-tooling requirement is implemented and tested by three read-only utilities:

| Tool | Output | Important limitation |
| --- | --- | --- |
| `tools/firmware-analyzer/facts.py` | File size/SHA-256, bounded MZ header/entry facts, selected signature offsets, and pairwise same/different/unpaired byte counts. | Counts compare file offsets only; they do not infer runtime mapping or firmware semantics. |
| `tools/firmware-analyzer/aligned_compare.py` | Hashes, shifted byte equality, aligned candidate-block diversity, unique reference-block matches, and displacement counts. | Only aligned blocks are counted; the diversity and uniqueness filters are heuristics and do not prove code, padding, or physical correspondence. |
| `tools/firmware-analyzer/firmware_layout.py` | Hash, homogeneous `00`/`FF` runs above a configurable threshold, and uniform blocks at a configurable block size. | Uniformity is a byte pattern, not a semantic padding or erased-flash classification. |

The corresponding tests are `tests/test_facts.py`, `tests/test_aligned_compare.py`, and `tests/test_firmware_layout.py`. They cover MZ arithmetic, signature offsets, unequal lengths, shifted bounds, repeated/informative blocks, fill-run thresholds, uniform blocks and invalid block sizes. The tools accept raw bytes and report file offsets; none reads hardware or executes firmware.

Examples:

```powershell
python tools/firmware-analyzer/facts.py firmware/original/HIGHROM.BIN firmware/vendor/v15.bin
python tools/firmware-analyzer/aligned_compare.py firmware/original/HIGHROM.BIN firmware/vendor/v15.bin --shift 0x20000
python tools/firmware-analyzer/firmware_layout.py firmware/original/HIGHROM.BIN --minimum-run 0x100 --block-size 0x1000
```

Existing measured comparisons and their provenance remain in `docs/findings/aligned-firmware.md`; this file records the reusable tool surface and acceptance evidence. Completion of this F1A item does not complete F1C firmware-region mapping or establish that HIGHROM is a physical flash dump.
