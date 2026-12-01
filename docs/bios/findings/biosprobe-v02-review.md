# BIOSPROBE v0.2 build, static audit, and QEMU fail-closed review

Status: **offline build, static audit, and QEMU fail-closed tests passed;
NOT approved for physical hardware execution** until independent human review
and explicit authorization.

## Reproducible build and binary identity

- Source: `tools/biosprobe-v02/biosprobe_v02.asm`
- Container: `ferric-dos-build:gate0`
  (`sha256:ed5e71c4d1781f23fb07020d0d86da9d2b48344147c43f832467d759711c5dc5`,
  NASM 2.16.01, `--network none`)
- Output size: `17600` bytes
- Output SHA-256: `6cee15afb432396fa5316b9906cc2c1198b2319e2d75ae14aa7b5387d972933c`

## Static safety audit

```powershell
python tools/firmware-analyzer/audit_biosprobe_v02.py exports/comparisons/biosprobe_v02.com --code-size 0x240
```

- **VERIFIED:** `passed: true`, `forbidden: []`.
- **VERIFIED:** zero `IN`/`OUT`/`INS`/`OUTS`, zero `WRMSR`/`LGDT`/`LIDT`/`MOV CRx`.
- **VERIFIED:** only `INT 0x1a` (PCI BIOS), `INT 0x15` (`AH=87h`), and
  `INT 0x21` (DOS file/console/exit) are invoked.

## QEMU fail-closed tests

```powershell
docker run --rm --network none -v 'D:\bios:/work:ro' -v 'D:\ferric-dos\out\ferric-dos-pxe.img:/input.img:ro' sha256:ed5e71c4d1781f23fb07020d0d86da9d2b48344147c43f832467d759711c5dc5 sh /work/tools/biosprobe-v02/test_qemu.sh
```

- **VERIFIED:** no-argument invocation exits with `ERRORLEVEL = 1` (usage error).
- **VERIFIED:** `BIOSPRO2.COM OUT.BIN` on QEMU i440FX (`-machine pc -cpu pentium3`)
  exits with `ERRORLEVEL = 5` (chipset mismatch) before creating `OUT.BIN`.
- **Limits:** emulator tests do not establish physical hardware safety, target
  BIOS `INT 15h/87h` behavior, or physical flash identity.


## Owner-executed Dynabook capture verification (`dynabook.bin`)

- **VERIFIED, exact size and integrity:**
  - Private capture: `dynabook.bin` (Git-ignored)
  - Size: `524,288` bytes (`0x80000`)
  - IEEE 802.3 CRC-32: `88A7D32D`
  - SHA-256: `24af68a2df6828fab9734910a776e1fbab2add7ecf2ef44eb17bf3377e36212a`
- **VERIFIED, byte-for-byte match with `HIGHROM.BIN`:**
  - `python tools/firmware-analyzer/verify_capture_pair.py firmware/original/HIGHROM.BIN dynabook.bin`
    returned `equal_bytes: true`, `repeatable: true`,
    `physical_flash_identity_proven: false`.
  - Because `biosprobe_v02.com` enforces real mode (`CR0.PE == 0`) and
    `INT 1Ah` PCI BIOS preflight (`10b9:1644` / `10b9:1533` / `10b9:7101`),
    this independently reproduces the `0xfff80000..0xffffffff` BIOS-visible
    capture without Jemm/EMM386 V86 interception.
- **Limitation:** agreement demonstrates repeatability of the BIOS-visible
  high-memory window, not direct physical flash-chip contents or recovery
  qualification.
