# Static I/O inventory for flash candidates

`tools/firmware-analyzer/io_inventory.py` reports only direct x86 `IN` and `OUT` instructions decoded by Capstone within a caller-selected bounded range. It records instruction offsets, bytes and operands. It does not resolve the value in `DX`, follow calls, identify a chipset register, or execute any instruction.

Commands and results:

```powershell
python tools/firmware-analyzer/io_inventory.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x1e0c --size 0x1f1
python tools/firmware-analyzer/io_inventory.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x2ac4 --size 0xd4
python tools/firmware-analyzer/io_inventory.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x296c --size 0x180
python tools/firmware-analyzer/io_inventory.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x29b3 --size 0x120
```

| Image/range | Instructions decoded | Direct I/O findings |
| --- | ---: | --- |
| v4.24 `0x1e0c..0x1ffc` | 138 | none |
| v4.29 `0x2ac4..0x2b98` | 62 | none |
| v4.24 configuration helper `0x296c..0x2aec` | 136 | `OUT DX,AX` at `0x29a5` and `0x29e6` |
| v4.24 cleanup helper `0x29b3..0x2ad3` | 102 | `OUT DX,AX` at `0x29e6` |

This supports the existing static observation that the identification candidate delegates some configuration work to helpers. The candidate body itself contains no direct I/O in these bounded decodings; the helper outputs use a register-held port, so the inventory cannot establish CF8/CFC or port `0x1882` without separate register dataflow. The v4.29 helper equivalent still needs a separately validated range. The findings are static and may include disassembly-context limitations; they do not establish a safe read path, flash identity, readback verification, or restoration behavior.

Synthetic tests in `tests/test_io_inventory.py` cover direct `IN`/`OUT` recognition and invalid ranges. No updater or hardware was executed.
