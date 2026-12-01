# Decoded-stage boundary evidence

`tools/firmware-analyzer/branch_targets.py` inventories only direct near call/jump targets in a bounded x86-16 range. It reuses the segment-aware Capstone disassembler, reports the source and target offsets, and marks whether each target is inside the decoded image and inside the requested range. It does not follow indirect/far transfers, classify every byte as code, or claim that a target is executable.

Reproduction against the known decoded-stage hashes:

```powershell
python tools/firmware-analyzer/branch_targets.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x24 --size 0x40
python tools/firmware-analyzer/branch_targets.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x41 --size 0x40
python tools/firmware-analyzer/branch_targets.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x88aa --size 0x70
```

The first two bounded ranges each decode 34 instructions and expose the known entry jump only: v4.24 `0x24 -> 0x88aa`, v4.29 `0x41 -> 0x8cc4`. Both targets are inside their decoded image but outside the small entry window. The v4.24 target window decodes 40 instructions and exposes 28 direct transfers, all with targets inside the decoded image; many leave the window and several are calls to other stage offsets. This is useful edge evidence, not a recovered function graph.

The parser and synthetic tests in `tests/test_branch_targets.py` verify near-target arithmetic, image/range classification and invalid ranges. The decoded stages remain mixed code/data; indirect transfers, far calls, runtime segment state and alternate updater modes remain unresolved. No updater or hardware was executed.
