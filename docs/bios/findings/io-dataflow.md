# Updater I/O register provenance

## Scope

This is a bounded, read-only Capstone scan. `io_dataflow.py` tracks only simple
`DX` assignments (`MOV DX, immediate`, `MOV DX, [memory]`, and immediate
`ADD/SUB`) and annotates subsequent `IN`/`OUT` instructions. Calls, stack loads,
partial-register writes and other control-flow joins invalidate the state. It
does not execute code or infer chipset semantics.

## Results

Inputs are the private decoded-stage files already recorded in the source
manifest. Reproduction commands:

```powershell
python tools/firmware-analyzer/io_dataflow.py firmware/unpacked/chgbiosa-424-stage1.bin --start 0x296c --size 0x180
python tools/firmware-analyzer/io_dataflow.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x2ac4 --size 0x200
python tools/firmware-analyzer/io_dataflow.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x3f1b --size 0x100
python tools/firmware-analyzer/io_dataflow.py firmware/unpacked/chgbiosa-429-stage1.bin --start 0x38aa --size 0x70
```

- **VERIFIED, v4.24:** configuration helper `0x296c` loads `DX=0x1882` at
  `0x299f` and performs four `OUT DX,AX` writes from `0x29a5`; cleanup helper
  `0x29b3` repeats the same port load at `0x29e0` and writes from `0x29e6`.
  The loops write `AX=0x14..0x17` and `0xfc14..0xfc17`, respectively.
- **VERIFIED, v4.29 entry body:** bounded range `0x2ac4..0x2cc4` has no direct
  `IN` or `OUT`; its active identification branches use `ES:[EBX]` reads and
  writes, including `EBX=0xfff80000`, plus an indirect call through `[0x0b80]`.
- **VERIFIED, v4.29 common configuration path:** helper `0x38aa` has a
  separate branch that also loads `DX=0x1882` and emits four writes at
  `0x38fd`. Its other branch calls `0x4711`/`0x474a`; those calls are not
  equated here with the v4.24 `0x296c` helper.
- **VERIFIED, v4.29 platform-register path:** helper `0x3f1b` loads a base
  port from word `[0x168b]`, adds `0x28` or `0x30`, and performs `IN/OUT` on
  those computed ports. The separate status helper `0x2d41` uses word
  `[0x1689]` as its base and performs additional port I/O.

## Interpretation and limits

The v4.24 helper's port value is now directly established as `0x1882` for the
bounded sequences; this removes the earlier “register-held port unknown” caveat
for those two sites. It still does not prove what the port controls, whether
the writes are required for flash access, or whether state is restored on every
exit. The v4.29 entry body is not a byte-for-byte helper equivalent: its direct
active path is memory-mapped and its port operations are split into common
helpers with state-dependent base addresses. Runtime values of `[0x1689]` and
`[0x168b]`, descriptor/cache state, caller preconditions, and cleanup coverage
remain unverified. No updater was executed and no hardware I/O occurred.
