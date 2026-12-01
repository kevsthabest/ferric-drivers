# Toshiba DynaBook SS 2000M — BIOS and hardware technical reference

**Model:** DS75P/2 (PP20M75P2F3Q)  
**Project:** Ferric BIOS / Ferric DOS  
**Revision:** 1.0 — 2026-11-27  
**Status:** Read-only research baseline; not a flashing guide.

## 1. Scope and evidence

This reference consolidates the uploaded BIOSPROBE captures, the Gate F1 analyzer inventory and the Ferric DOS hardware documentation. Binary observations were rechecked against the original files. A runtime memory snapshot is not a physical flash read. Register values describe the captured state, not universal initialization defaults. No firmware or hardware was modified. OEM firmware and original raw captures are not redistributed in this reference bundle.

Evidence labels: **Capture** = directly decoded bytes; **Repository** = earlier physical test evidence; **Inference** = interpretation requiring validation. A string or signature is not proof of executable support.

### Capture manifest

| File | Bytes | SHA-256 | Meaning |
|---|---:|---|---|
| `HIGHROM.BIN` | 524,288 | `24af68a2df6828fab9734910a776e1fbab2add7ecf2ef44eb17bf3377e36212a` | High physical ROM window, 0xFFF80000–0xFFFFFFFF |
| `LOWROM.BIN` | 262,144 | `b06839f9a05987f46fd32c8d8d584659926bfcbefc86d682a0966de18e8e32ca` | Legacy physical window, 0xC0000–0xFFFFF |
| `ACPIHI.BIN` | 65,536 | `8644868ce2c27c76c754e9744146a92010b8843b009d295f4ac0a24a3d44042d` | ACPI reclaim window, 0x0EFF0000–0x0EFFFFFF |
| `PCI.BIN` | 7,800 | `c9659d737931143d6e399d70f168892956476c8df058a573a5c47369a957576b` | 30 configuration records of 260 bytes |
| `E820.BIN` | 264 | `c67efce362321df77a5579c50c1d32c118dd98efe2f0d1ea6e8501a66daf4bcd` | 11 records of 24 bytes |
| `IVTBDA.BIN` | 1,280 | `ff9b69b8be5e6339e0b0e0be085664addca5c0631a8f7fa17dd3beaf17f31382` | IVT and BDA, physical 0x00000–0x004FF |
| `EBDA.BIN` | 1,024 | `91fd9dbe4d5a5fd8a32c47425d44e07358443d88ddc196ecd52b491fd32382b9` | First 1 KiB of EBDA |
| `CMOS.BIN` | 128 | `4cfdadd624e69bee7cd60618ee7a4631dd53ff0d088477619ab20a19a881bd23` | 128 selector positions; RTC C skipped |
| `BIOS.TXT` | 335 | `1a678455ddc6a09bc142b89d70a40b60de5740e4eca7515e6d4180795f42294a` | Repeat-run log |
| `HIGH.TXT` | 376 | `fa3cb276c0bc194efa518b622e92f7be05e5de60be1f97265572bcaab708334d` | High capture log |
| `CMOS.TXT` | 353 | `315416d8cc3a6fe6b6d6b330a500b16af70da614f3974280d9ca5d9eb4279a0f` | CMOS capture log |

The standard log reports skipped files (existing or create failure); the high and CMOS logs report successful closes. Sizes and parseable structures independently corroborate the binary captures. BIOSPROBE scans PCI buses 0–2, reads 256 configuration bytes per responding function and does not size BARs. E820 records have 20-byte legacy data plus a zero-filled extended field in this capture. CMOS index 0x0C is a deliberate FF placeholder because RTC register C clears on read. The selector and NMI state are temporarily manipulated by the capture program.

## 2. Platform identity

| Component | Identification | Evidence |
|---|---|---|
| Model | DynaBook SS 2000M DS75P/2, PP20M75P2F3Q | Repository/model identification |
| BIOS | TOSHIBA Version 1.20, 07/25/2002 | SMBIOS type 0, LOWROM |
| SMBIOS | 2.3 | Entry point 0xF02D0 |
| System / board | TOSHIBA Portable PC, system v1.0, board A0 | SMBIOS types 1/2 |
| CPU | Intel Pentium III-M Tualatin, 750 MHz, CPUID 06B1 | SMBIOS + repository HWSCAN |
| Instruction set | FPU, TSC, MSR, CMOV, MMX, SSE; no SSE2 | Repository HWSCAN |
| RAM | 256 MiB SDRAM installed | Repository + SMBIOS type 17 |
| RAM descriptors | Two SMBIOS type 17 records; see discrepancy below | SMBIOS |
| Chipset | ALi M1644 / M5247 / M1533 / M5229 / M7101 | PCI IDs |
| Graphics | Trident CyberBlade XP-Ai1, 1023:8820 | PCI and option ROM |
| Internal drive | Toshiba MK2003GAH 20 GB ATA-5; EDD 2.1, 39,062,520 × 512-byte sectors | Repository HWSCAN |
| Power firmware | APM 1.2; ACPI RSDP revision 0 | Repository + capture |

**Memory inventory:** SMBIOS type 17 records report one 256 MiB device and one unpopulated device (size fields at offset 12 are 0x0100 and 0x0000). This agrees with the reported 256 MiB installed capacity; the descriptors do not establish the physical module arrangement.

SMBIOS entry: 31 bytes, checksum valid; intermediate DMI checksum valid; table at 0xEC000, 1,083 bytes, 37 records. Type 8 lists microphone, headphone, docking, three USB connectors, LAN and external monitor. Type 9 lists PCMCIA0, SD CARD and CF CARD (firmware descriptors, not proof of accessible physical connectors). Type 10 lists USB, SOUND and ETHERNET. Type 22 describes a Toshiba LP639E battery, dated 02/17/05; this is firmware inventory, not a live battery reading. Serial/UUID values are omitted from this document.

## 3. Physical memory map (E820.BIN)

| Start | End inclusive | Bytes | Type |
|---|---|---:|---|
| `0x00000000` | `0x0009FBFF` | 654,336 | 1 — usable |
| `0x0009FC00` | `0x0009FFFF` | 1,024 | 2 — reserved |
| `0x000E0000` | `0x000EE7FF` | 59,392 | 2 — reserved |
| `0x000EE800` | `0x000EEDFF` | 1,536 | 2 — reserved |
| `0x000EEE00` | `0x000EEFFF` | 512 | 4 — ACPI NVS |
| `0x000EF000` | `0x000EFFFF` | 4,096 | 2 — reserved |
| `0x000F0000` | `0x000FFFFF` | 65,536 | 2 — reserved |
| `0x00100000` | `0x0EFEFFFF` | 250,544,128 | 1 — usable |
| `0x0EFF0000` | `0x0EFFFFFF` | 65,536 | 3 — ACPI reclaim |
| `0x0F000000` | `0x0FFFFFFF` | 16,777,216 | 2 — reserved |
| `0xFFF80000` | `0xFFFFFFFF` | 524,288 | 2 — reserved |

This capture has 639 KiB conventional memory and EBDA at 0x9FC00; the earlier repository HWSCAN reports 635 KiB and EBDA reservation at 0x9EC00. The earlier scan also reserves an additional region below 0x0EFF0000. These are distinct boot-state observations, not contradictory fixed hardware capacities. The E820 map does not enumerate every MMIO allocation or every physical hole.

## 4. PCI hardware and live configuration

PCI.BIN contains 30 responding functions; 14 platform functions plus two CardBus responses remain after excluding 14 mirrored audio/VGA function records. The extra CardBus function 02:00.1 reports header 0x80 and class 070002; it is not established as an independently usable device. Non-multifunction audio and VGA function 0 have identical register payloads across functions 1–7 (verify in raw appendix); do not allocate resources to these aliases. The probe only scans through bus 2; CardBus bus 3 is not scanned.

| BDF | PCI ID | Component | Rev | Command | BAR0 raw | IRQ line/pin |
|---|---|---|---|---|---|---|
| `00:00.0` | `10B9:1644` | ALi host bridge | `01` | `0007` | `F0000008` | `00/00` |
| `00:01.0` | `10B9:5247` | ALi PCI/AGP bridge | `00` | `0007` | `00000000` | `00/00` |
| `00:04.0` | `10B9:5229` | ALi IDE | `C3` | `0005` | `00000000` | `FF/01` |
| `00:06.0` | `10B9:5451` | ALi AC’97 | `01` | `0007` | `0000ED01` | `0B/01` |
| `00:07.0` | `10B9:1533` | ALi ISA bridge | `00` | `000F` | `00000000` | `00/00` |
| `00:08.0` | `10B9:7101` | ALi power management | `00` | `0000` | `00000000` | `00/00` |
| `00:0a.0` | `8086:1229` | Intel 82550 Ethernet | `0D` | `0007` | `F7EFE000` | `0B/01` |
| `00:0c.0` | `1033:0035` | NEC OHCI | `41` | `0006` | `F7EBF000` | `0B/01` |
| `00:0c.1` | `1033:0035` | NEC OHCI | `41` | `0006` | `F7EBE000` | `0B/02` |
| `00:0c.2` | `1033:00E0` | NEC EHCI | `02` | `0006` | `F7EBDF00` | `0B/03` |
| `00:11.0` | `1179:0617` | Toshiba ToPIC CardBus | `32` | `0007` | `F7E00000` | `0B/01` |
| `00:11.1` | `1179:0617` | Toshiba ToPIC CardBus | `32` | `0007` | `F7E01000` | `0B/02` |
| `00:12.0` | `1179:0805` | Toshiba SD controller | `03` | `0002` | `F7EBDC00` | `0B/01` |
| `01:00.0` | `1023:8820` | Trident VGA | `82` | `0007` | `FC000000` | `0B/01` |
| `02:00.0` | `168C:001A` | Atheros AR2413 Wi-Fi | `01` | `0006` | `F7D00000` | `0B/01` |
| `02:00.1` | `168C:FF96` | Unverified CardBus response | `01` | `0000` | `00000001` | `00/01` |

BAR0 on bridges is not sufficient to describe bridge windows. IRQ FF means unassigned/unknown, not IRQ 255 physically. PCI command bits 0/1/2 enable I/O, memory and bus mastering. Full raw configuration dwords for every responding function are supplied in `pci-registers.csv`.

### Earlier boot-state comparison (Ferric DOS repository)

| Device | Earlier HWSCAN | BIOSPROBE capture |
|---|---|---|
| Audio | BAR0 0x1, IRQ FF | BAR0 0xED01, IRQ 11, command 7 |
| Ethernet | BAR0 0xF7EFF000 | BAR0 0xF7EFE000, IRQ 11 |
| OHCI #1 | BAR0 0xF7EBF000 | Same, IRQ 11 |
| OHCI #2 | BAR0 0, IRQ FF | BAR0 0xF7EBE000, IRQ 11 |
| EHCI | BAR0 0, IRQ FF | BAR0 0xF7EBDF00, IRQ 11 |
| CardBus | BAR0 0, IRQ FF | BAR0 0xF7E00000 / 0xF7E01000, IRQ 11 |
| SD | BAR0 0, IRQ FF | BAR0 0xF7EBDC00, IRQ 11 |

The later dump is not a pristine POST snapshot; the reason for the different configuration is unknown. Do not hard-code these addresses into firmware; allocate resources and validate ownership/overlap first.

### PCI IRQ routing ($PIR)

Physical 0xF0200, length 128 bytes, version 1.0, checksum valid. Router bus 0, device 7 function 0, ID 10B9:1533. Six entries; nonzero links advertise bitmap 0x0800 (IRQ 11). The table is a routing declaration, not proof every device shares an interrupt safely.

| Bus:device | INTA link | INTB link | INTC link | INTD link | Slot |
|---|---:|---:|---:|---:|---:|
| 00:0C | 2 | 3 | 4 | 0 | 0 |
| 00:06 | 8 | 0 | 0 | 0 | 0 |
| 00:11 | 1 | 2 | 0 | 0 | 0 |
| 00:0A | 4 | 0 | 0 | 0 | 0 |
| 01:00 | 3 | 0 | 0 | 0 | 0 |
| 00:12 | 1 | 0 | 0 | 0 | 0 |

## 5. Firmware image layout

High capture: 512 KiB, base 0xFFF80000; offsets below are relative to HIGHROM.BIN. Low capture: 256 KiB, base 0xC0000. Physical flash chip size, bus, voltage and erase geometry are not established.

| Offset | Physical address | Observed structure |
|---|---|---|
| `0x10000` | `0xFFF90000` | Intel PXE option ROM, 59,392 bytes |
| `0x200FE` | `0xFFFA00FE` | Setup strings begin in this neighborhood |
| `0x28000` | `0xFFFA8000` | 55 AA marker, not a validated PCI option ROM |
| `0x30000` | `0xFFFB0000` | ACPI template, 64 KiB |
| `0x30110` | `0xFFFB0110` | DSDT, 20,765 bytes |
| `0x40090` | `0xFFFC0090` | RSDP template (pointer zero, invalid stored checksum) |
| `0x40200` | `0xFFFC0200` | $PIR signature |
| `0x4E008` | `0xFFFCE008` | v1.20 string |
| `0x4FFF5` | `0xFFFCFFF5` | 07/25/02 date string |
| `0x60000` | `0xFFFE0000` | Trident video option ROM, 49,152 bytes |
| `0x7C010` | `0xFFFFC010` | Recovery identifier 2000M v1.00 EC38 |
| `0x7FFF0` | `0xFFFFFFF0` | Reset-vector far jump |

Both validated PCI ROMs have legacy x86 code type 0 and final-image indicator 0x80. Intel ROM ID 8086:1229, embedded string “Initializing Intel(R) Boot Agent Version 4.1.03” at 0x100AF; do not confuse this with a previously observed boot-screen version. Video ROM ID 1023:8820, string “TOSHIBA Video BIOS V1.10” at 0x6AF78. Both image additive checksums equal zero. The runtime low video ROM differs by five bytes from the high image. The high image reset bytes `EA A0 3F 00 FC` encode far jump FC00:3FA0 (linear 0xFFFA0 after segment reload); reset-time ROM aliasing remains unverified. The date-like bytes near the high reset vector differ from the valid SMBIOS date; the date reported above is based on SMBIOS, not the high reset bytes.

### Candidate padding (not writable allocation)

| Offset start | End exclusive | Bytes |
|---|---|---:|
| `0x3526D` | `0x3FEE4` | 44,151 |
| `0x6C020` | `0x6FFFF` | 16,351 |
| `0x72000` | `0x77FEF` | 24,559 |
| `0x79000` | `0x7A000` | 4,096 |
| `0x7AFFF` | `0x7C000` | 4,097 |

Total 93,254 bytes (91.1 KiB). FF runs could be reserved or covered by checksums. Do not insert code until references, block boundaries, flash layout and integrity checks are understood.

### Low-memory firmware structures

| Physical | Structure |
|---|---|
| 0xC0000 | Trident video ROM, 48 KiB |
| 0xEC000 | SMBIOS table |
| 0xEEE00 | FACS, 64 bytes (NVS reservation is 512 bytes) |
| 0xF0090 | Valid ACPI RSDP, points to 0x0EFF0000 |
| 0xF0200 | Valid PCI IRQ routing table |
| 0xF02D0 | Valid SMBIOS entry point |

## 6. BIOS setup and recovery

The high image contains setup text, including SYSTEM SETUP (1/2), navigation hints (Space/Backspace change values, PgDn/PgUp change pages, Esc exit without saving, Home defaults, End save and exit). It also contains resource conflict and reboot prompts. The labels below are evidence of compiled strings only; visibility, applicability, descriptor boundaries and CMOS mappings are unverified. The full printable-string window with offsets is in `setup-strings.tsv`.

| Category | Strings / concepts |
|---|---|
| CPU / cache | CPU Cache, Level 2 Cache, Write-back, Write-through, Dynamic CPU Frequency Mode, Dynamically Switchable, Always High, Always Low |
| Boot / disk | Boot Priority, LAN, CD-ROM, FDD, Internal Hard Disk, PC Card, Second HDD, Enhanced, Standard IDE, Primary, Secondary |
| USB / PC Card | USB KB/Mouse, USB Emulation, USB-FDD, PC Card Controller, PCIC Compatible, CardBus/16-bit |
| Power | Battery Save, Cooling Method, Performance, Maximum, Battery Optimized, Processing Speed, CPU Sleep, Display Auto Off, Wake-up on LAN |
| Display | LCD, Simultaneous, Stretch, Semi-Bright, Super- |
| Resources | PCI BUS, PCI LAN, I/O PORTS, DMA, IRQ, Serial, Parallel, Setup by OS, resource conflict |
| Input | Keyboard, Fn key equivalent, Pointing Device, Auto-Selected |

Recovery strings at offsets 0x7C010–0x7C1A5 include 2000M v1.00 EC38, damaged BIOS/blocks, maintenance disk, BIOS update diskette, EC/KBC damaged and EC/KBC update diskette. These suggest recovery logic but do not establish the trigger, supported device, update format, block checksums or external recovery capability. No recovery procedure was tested.

## 7. ACPI tables and power management

Live RSDP OEM ID TOSHIB, revision 0, checksum valid; root at 0x0EFF0000. FADT header revision is 2 and length 132; this does not establish full ACPI 2.0 platform support. RSDT has two live entries: FADT at 0x0EFF0058 and DBGP at 0x0EFF00DC. The DBGP debug port table is 52 bytes, with a valid checksum in both captures. BOOT is separately found by scan at 0x0EFF0030; its presence does not imply it is in the live RSDT.

| Table | Live address | Live size | ROM offset | ROM size | Checksum |
|---|---|---:|---|---:|---|
| RSDT | `0x0EFF0000` | 44 | `0x30000` | 48 | Both valid |
| BOOT | `0x0EFF0030` | 40 | `0x30030` | 40 | Both valid |
| FACP | `0x0EFF0058` | 132 | `0x30058` | 132 | Both valid |
| DBGP | `0x0EFF00DC` | 52 | `0x300DC` | 52 | Both valid |
| DSDT | `0x0EFF0110` | 20,765 | `0x30110` | 20,765 | Both valid |

FACS at 0xEEE00, signature FACS, length 64, no standard ACPI checksum. FADT OEM table ID `750`, DSDT OEM table ID `2000M`, DSDT OEM revision 0x20020411, creator MSFT. DSDT is byte-identical in both captures. Exactly 14 bytes differ between the 64 KiB live region and template, including RSDT length/checksum/addresses and FADT pointers/checksum. See `acpi-runtime-diff.csv`.

### FADT register map

| Field | Value |
|---|---|
| SCI interrupt | IRQ 9 |
| SMI command | 0xB1 |
| ACPI enable/disable | 0x71 / 0x70 |
| PM1a event | 0xEE00, length 4 |
| PM1a control | 0xEE04, length 2 |
| PM2 control | 0xEF5C, length 1 |
| PM timer | 0xEE08, length 4 |
| GPE0 | 0xEE18, length 16 |
| GPE1 / PM1b | 0 (not declared) |
| FACS | 0x000EEE00 |
| DSDT | 0x0EFF0110 |
| Flags | 0x000006A5 |

Never write to these ports just from the address table. ACPI mode switching, SMI behavior and power sequencing require analysis and careful hardware testing.

### Sleep declarations

DSDT begins with AML Name objects for `_S0_`, `_S3_`, `_S4_`, `_S5_`. The packages encode four byte values, S0 = (0,0,0,0), S3/S4/S5 = (7,0,0,0) in this image. No corresponding `_S1_`/`_S2_` declaration was identified by the initial scan. A declaration is not proof that suspend, hibernation or resume works; do not directly apply these values to PM registers.

### AML identifiers

| Identifier | Standard intended purpose | First DSDT-relative byte offset |
|---|---|---|
| `_BIF` | Battery information | `0x2B12` |
| `_BST` | Battery status | `0x2CA5` |
| `_PSR` | AC adapter status | `0x31A2` |
| `_TMP` | Temperature | `0x3EA8` |
| `_CRT` | Critical temperature | `0x287F` |
| `_PSV` | Passive cooling threshold | `0x3F5F` |
| `_AC0` | Active cooling threshold | `0x3F0D` |
| `_PSS` | Performance states | `0xB3` |
| `_PCT` | Performance control | `0x7F` |
| `_BCL` | Brightness levels | `0x2539` |
| `_BCM` | Brightness control | `0x2599` |
| `_LID` | Lid status | `0x2A75` |
| `_PTS` | Prepare to sleep | `0x47AA` |
| `_WAK` | Wake handling | `0x4889` |

These are raw identifier matches, not verified callable methods or namespace paths. ACPICA disassembly was unavailable; no AML was evaluated. No `PNP0C09` literal was found; this does not exclude an EC implemented using encoded IDs or other mechanisms. Battery/thermal/brightness and sleep support remain research tasks.

## 8. Interrupt vectors, BDA and CMOS

BDA reports no standard COM or LPT addresses, 639 KiB base memory, EBDA segment 0x9FC0, equipment word 0x0027. EBDA capture starts with byte 0x01 (consistent with a 1 KiB size indicator). All 256 captured interrupt vectors are in `interrupt-vectors.csv`; selected values follow. These are runtime vectors and may point to TSRs, not ROM.

| INT | Captured target |
|---|---|
| `10h` | `C000:0110` |
| `11h` | `F000:F84D` |
| `12h` | `F000:F841` |
| `13h` | `CC2E:0088` |
| `15h` | `CCFC:044A` |
| `16h` | `F000:E82E` |
| `19h` | `CC00:0013` |
| `1Ah` | `F000:FE6E` |
| `2Fh` | `CFB3:0117` |
| `33h` | `0040:00F0` |
| `70h` | `0070:001D` |
| `73h` | `CD07:0688` |
| `74h` | `0040:00F5` |

CMOS: 128 bytes captured; register A=0x26, B=0x02 (BCD / 24-hour mode), D=0x80 (valid RAM/time bit), C deliberately skipped. The capture is not an atomic clock snapshot. Vendor-specific CMOS option offsets/checksums are not decoded. A CMOS restoration or modification utility has not been developed; raw values should be kept private and compared across controlled one-setting changes rather than written wholesale.

## 9. Ferric DOS real-hardware evidence

The following is summarized from the repository support matrix and hardware logs, not inferred from firmware strings. Functional means the cited test succeeded, not every feature is qualified for resume or all software.

| Subsystem | Evidence |
|---|---|
| PXE | Recovery image booted via PXELINUX/memdisk; return to Windows 98 SE confirmed |
| Protected mode / DMA | Resident DPMI coexistence, IRQ hooks, DMA CRC validation; largest conventional block 619,488 B in Gate 1 |
| Ethernet | Intel 82550, IRQ 11, mTCP DHCP and FTP functional |
| CardBus / Wi-Fi | ToPIC bridge powered and enumerated D-Link DWL-G630 C2, AR2413 168C:001A; WPA2, DHCP, DNS, ping and FTP demonstrated |
| Audio | M5451 AC’97, SB Pro 220h/IRQ5/DMA1, OPL3 388h, MPU-401 330h; Doom sound + MIDI and TTDX DIGPAK tested |
| Video | VBE 2.0+ modes and 800×600 / 1024×768 linear framebuffer switching tested |
| USB | NEC EHCI revision 0x0095, 5 ports, 2 companions, no EHCI legacy capability; 120,845,300-sector USB storage enumerated at high speed and exFAT mounted; clean shutdown reported |
| Power | M7101 PM I/O 0xEE00, SMBus 0xEF00; CPU throttling works; no smart battery ACK at 0x0B in cited capture |
| SD | Toshiba 1179:0805 rev 03, controller MMIO responds; empty-slot status 0x00800400, inserted-card read not demonstrated in cited log |

The existing driver work is a valuable starting point for a standalone firmware payload but depends on DOS/DPMI services in places. The SD controller is not established as generic SDHCI. USB mass-storage mounting is not the same as booting via INT 13h.

## 10. Firmware engineering decisions and remaining unknowns

- **First:** preserve original captures; identify flash chip, geometry, voltage and interface; obtain matching independent flash reads and establish hardware recovery before flashing.
- **Offline analysis:** map reset-time aliases, setup descriptors, option ROM loader, firmware integrity blocks and recovery entry conditions; disassemble AML.
- **Non-flashing prototype:** PXE-loaded boot manager; USB sector read/CRC test, memory/DMA ownership, controller cleanup, then chainload disposable boot image. INT 13h/EDD drive mapping follows validation. SD follows real inserted-card reads.
- **Integration:** an option ROM harness is separate from proof Toshiba loads arbitrary embedded images. Validate on emulator and physical hardware with a recovery plan. No cross-flashing sibling BIOS packages.
- **Compatibility:** preserve original POST, memory setup, EC/thermal protection, disk services and DOS/Windows 98 boot behavior. Game sound/music/mouse functionality requires regression tests.

## 11. Sources and reproduction

Original files: see manifest in §1. Capture format: BIOSPROBE v0.1 `biosprobe.S` from BIOSPROBE.zip. Prior analysis: Ferric Firmware Gate F1 `analyze.py` and `results/inventory.json`. The companion CSV/TSV files were regenerated directly from the uploaded bytes using Python 3.

Repository evidence (main branch, earlier captures):
- [Hardware directory](https://github.com/kevsthabest/ferric-dos/tree/main/docs/hardware)
- [Support matrix](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/SUPPORT-MATRIX.md)
- [HWSCAN](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-hwscan.txt)
- [EHCI silicon capture](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-ehci.txt)
- [M7101 / SD capture](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-m7101-sd.txt)

This is a static technical reference, not a complete BIOS disassembly, motherboard schematic, or validated flash image. No new hardware testing or repository edits were performed.
