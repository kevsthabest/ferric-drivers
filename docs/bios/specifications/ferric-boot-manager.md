# Ferric Boot Manager (F2) — Architecture Specification

Status: **draft architecture specification** (zero firmware modification).

## 1. Mission and safety boundary

Ferric Boot Manager is a standalone pre-OS boot environment for the Toshiba
Dynabook SS 2000M (Pentium III-M, ALi M1644T/M1535B/M7101, NEC uPD720100A USB
2.0, Toshiba TC6371AF SD) loaded via PXE (Intel `8086:1229` Option ROM) or an
existing bootloader without modifying system flash or CMOS.

- Never writes to system NOR flash, CMOS, or EC/KBC firmware.
- Restores CPU/PIC/PCI/DMA state cleanly before chainloading any MBR/VBR.

## 2. Execution stages

1. **Stage 0 (16-bit real-mode NASM entry, `0x7c00`):**
   - Preserves boot drive (`DL`), queries `INT 15h/E820` memory map, enables
     A20 safely, loads a flat 32-bit protected-mode GDT, and transfers control
     to the Rust `no_std` core.
2. **Stage 1 (32-bit protected-mode Rust `no_std` core):**
   - PCI bus enumeration (`INT 1Ah` or reviewed Mechanism-1 config space).
   - Native block drivers:
     - NEC uPD720100A USB 2.0 (OHCI/EHCI + Bulk-Only Mass Storage).
     - Toshiba TC6371AF SD/SDHC controller.
   - Interactive boot device selector, MBR/partition table parser, and
     hardware diagnostics screen.
3. **Stage 2 (Real-mode `INT 13h` thunk & chainloader):**
   - Installs a compact conventional-memory `INT 13h` disk-service shim
     (EDD 2.1 `AH=41h/42h/48h` + legacy `AH=02h/08h`) backed by the selected
     USB/SD device, or cleanly unhooks before chainloading native IDE.
   - Loads target MBR/VBR to `0000:7C00`, sets `DL`, restores real-mode IVT
     and PIC masks, and far-jumps to `0000:7C00`.

## 3. Verification gates

1. Offline unit tests for partition parsing, EDD packet validation, and driver
   state machines.
2. QEMU (`-machine pc -cpu pentium3`) boot, menu, USB mass-storage read, and
   MBR chainload tests before any Dynabook PXE test.
