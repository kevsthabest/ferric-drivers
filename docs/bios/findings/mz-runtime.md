# MZ runtime layout parser

`tools/firmware-analyzer/mz_runtime.py` parses a DOS MZ image without executing it. For an explicit hypothetical DOS load segment it validates the header and relocation-table bounds, reports the file entry offset, and reports each relocation's original word, relocated word, logical target segment and file offset. The load segment is an analysis parameter; it is not a machine observation.

Run:

```powershell
python tools/firmware-analyzer/mz_runtime.py 32000V15/chgbiosa.exe --load-segment 0x1000
python tools/firmware-analyzer/mz_runtime.py 32000V17/chgbiosa.exe --load-segment 0x1000
```

Results reproduced from the supplied images:

| Image | SHA-256 | Entry | Relocation targets (file offset: original word) |
| --- | --- | --- | --- |
| v4.24 / `chgbiosa.exe` | `eeb478673cb30aa6b2c3d5308cf78e2257776f5805b999b34b923b71e930ead2` | `1000:007f`, file offset `0x27f` | `0x28f:0x075c`, `0x2a9:0x165c` |
| v4.29 / `chgbiosa.exe` | `cd5d1b5867c29c1eb9dfa5421449ebffd4e96888041301358569db2e8604fda0` | `1000:007d`, file offset `0x27d` | `0x28d:0x07b4`, `0x2a7:0x16b4` |

With load segment `0x1000`, relocation words become `0x175c`/`0x265c` and `0x17b4`/`0x26b4`, respectively. These are the values DOS would add to the loaded image words under that hypothetical segment. The tool does not infer the actual DOS load segment, execute the relocated code, reconstruct the decoded-stage segment cache, or establish any physical address.

Synthetic tests in `tests/test_mz_runtime.py` cover entry arithmetic, relocation arithmetic, invalid signatures, load-segment bounds and truncated images. No updater or hardware was executed.
