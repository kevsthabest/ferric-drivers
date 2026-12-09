# Standalone ToPIC95 / AR2413 qualification
Status: experimental, fixed slot-zero C4.12 activation and restoration qualified on the owner's SS2000M only. Child DMA and networking are not qualified. Never use this branch to replace a known-good boot configuration.

## Gate A: read-only baseline
- Cold boot without FERRIC.JLM, I8255X.JLM or other CardBus owners.
- Capture complete PCI config and E820/ACPI resource evidence. Confirm ALi 1644/5247 and Toshiba 1179:0617 revision 32; record both functions and interrupt routing.
- Load FRES, CARDBUS, ATH5K in that order. Run ATHDIAG on the inactive bridge and capture output.
- Expected: two bridges on the target laptop if both functions are present, no eligible powered child, probe=5, install=5, stop=0. Audit 0 means clear PCI preflight only, not firmware authorization. Slot 1 may report bus conflict because the other bridge holds a firmware placeholder.
- Run ATHSCAN; expect status 5 with no child. ATHINIT must reject disconnected install with status 5. Confirm INT 60h unchanged.
- Unload ATH5K, CARDBUS, FRES. Repeat PCI captures; no device programming should have occurred.
- Stop on unexpected results. Do not change activation constants.

## Gate B: authorize physical resources (engineering)
Compare the target's PCI BAR lengths and firmware resource reservations to the proposed socket and child apertures, including secondary/subordinate bus windows, aliases, prefetch windows and graphics. A BAR base alone is insufficient. Avoid writing all ones to live BARs. Require explicit evidence of non-overlap, a known reset/power recovery path and reversible bridge snapshots. Test one socket at a time. No DMA.

The measured firmware/resource baseline authorizes only the fixed slot-zero proposal; it is not portable authorization for another machine, slot, or PCI layout. The first offline follow-up exercises every broker claim refusal and partial rollback. No PCI access, socket mapping, or power-up may begin after a partial claim. A failed rollback retains only the unreleased claims and blocks restart until verified cleanup.

## Gate C: controlled activation (qualified C4.12 path only)
After authorization, stage decode-off/reset-asserted configuration, verify each write, map socket, power 3.3 V, identify exact 168C:001A child. Record status at every step and verify rollback on removal, timeout and mapping failure. Check writable masks rather than treating volatile/W1C bits as restorable.

Mastering rule, corrected 2026-12-01 against the ToPIC97 register specification: the bridge's Bus Master bit is not the DMA gate — the specification defines it as the ability to act as a master on the CardBus, without which the bridge cannot forward host memory accesses to the card at all (the C4.3–C4.11 all-ones child MMIO reads under bridge command 2 are the physical proof). Gate C therefore runs the bridge at command 6 (memory + CardBus mastering, I/O off) and keeps the child memory-only at command 2. The DMA gate is the child's Bus Master bit plus descriptor programming, exercised only from Gate D.

## Gate D: DMA isolation (future engineering build only)
Use a sacrificial, retained DOS allocation, verify physical contiguity and guards, initialize ring before enabling mastering. Validate engine idle, PCI child and bridge BME off, posted-write behavior and outstanding transactions. A delay/readback alone is insufficient evidence. Verify canaries, repeat shutdown and check for late writes with suitable instrumentation. On uncertainty keep memory and module resident and cold boot. Never free the block on failed stop. A test pass is not a hardware specification.

## Gate E: networking (future)
Supply a fresh external random nonce for every association. Test passive scan, known WPA2-PSK AES AP, DHCP, ARP, TCP, group rekey, repeated connect/disconnect, packet receiver release, removal and reboot recovery. Compare large and multi-file transfers against checksums. Test Ethernet vector conflict and restoration. Keep credentials out of logs and source control.

C4.12 formally passed on profile 8 with source `7b151ae2739b8e41029f313872450e8f1753b10e` and source artifact `15758745084`; see [issue #13](https://github.com/kevsthabest/ferric-drivers/issues/13#issuecomment-7387999206). It established the fixed slot-zero resource and memory-only child path, both SREV reads, and cleanup on this hardware. The bridge forwarding bit is not child DMA authorization. The next independent gate is a reviewed drain contract: define proof of engine idle, bus isolation and completion of outstanding writes before considering any DMA-capable hardware attempt. Keep all DMA entry guards closed. QEMU/host tests are not evidence of physical DMA drain or networking.

## Standalone DOS utilities (experimental)
ATHCONN checks the stage-4 probe and the resident's DMA policy before
opening NONCE.BIN, prompting for credentials or allocating DMA. A closed
policy returns status 6 with an explanation; an older resident without the
policy query refuses with status 5. A policy reply never grants DMA; both
runtime guards still apply. An eligible connection requires a fresh, exactly 32-byte NONCE.BIN generated by a trusted external CSPRNG per attempt; do not reuse or distribute it. SSID/channel/BSSID and passphrase are entered without echo. The request buffer is wiped, but full secret erasure is not guaranteed. On success or uncertain cleanup the utility stays resident. ATHSTOP releases the packet bridge and device lease after application receivers unregister; DOS TSR allocations remain until reboot by design. Do not treat successful stop as permission to manually free TSR memory. No live connection is possible with current gates closed. The DOS client
preflight can be tested offline with NASM, Python Unicorn and
`python3 -m unittest scripts.test_athconn_preflight`.

## Captured resource reconciliation (2026-11-21 baseline)

Source: private parent repository `docs/hardware/dynabook-ss2000m-cardbus.txt` and `dynabook-ss2000m-hwscan.txt`, pre/post CBINIT captures. The proposed addresses match the legacy successful slot-0 configuration, but this is historical evidence only.

| Resource | BIOS boot | Legacy configured / proposed |
|---|---|---|
| 00:11.0 socket | BAR 0 | F7E00000–F7E00FFF |
| 00:11.1 socket | BAR 0 | F7E01000–F7E01FFF |
| Slot 0 child window | 0 | F7D00000–F7DFFFFF |
| Slot 1 child window | 0 | F7C00000–F7CFFFFF |
| Secondary/subordinate | 3/3, 4/4 | 2/2, 3/3 |
| IRQ | FF, pins 1/2 | 11 |
| Child slot 0 | none enumerated | 168C:001A, BAR F7D00000 |

The raw config dword at 18h is authoritative; the formatted bus=80/00/80 field in the old probe is inconsistent with raw bytes. Slot 1's proposed bus 3 collides with slot 0's unassigned firmware placeholder until slot 0 is reconfigured. Do not treat an unassigned BAR as authorization.

Other captured bases: F0000008 (host aperture), F7EFF000 (8255x), F7EBF000 (OHCI), FC000000 (graphics). E820 reports RAM/reserved ranges through 10000000 and ROM FFF80000–FFFFFFFF; it does not establish ownership of the unlisted high PCI MMIO space. No verified sizes of all active BARs or ACPI root bridge resource windows are available in these two captures. Firmware authorization remains false. Capture root bridge resources and actual aperture sizes independently before allowing activation.

Gate A package is diagnostic only: extract the CI artifact, copy FRES.JLM, CARDBUS.JLM, ATH5K.JLM, ATHDIAG.COM, ATHSCAN.COM, ATHINIT.COM, ATHSTOP.COM and WIFIGATE.BAT to an isolated test directory. Run WIFIGATE from a cold boot without existing hardware owners. Do not include FERRIC.JLM in this test. Preserve WIFIGATE.TXT and the screen output. The batch does not modify boot files.

## Baseline capture package

Also copy CBPROBE.COM. WIFIGATE.BAT now saves CBPRE.TXT before loading any modules, CBPOST.TXT after unloading and WIFIGATE.TXT for the intermediate status. The CBPROBE bus field now reads configuration offset 18h (not 14h) and the configuration address latch is restored after each read with interrupt flags preserved. Compare raw dwords, especially command, BAR, bus/window and bridge control. Volatile status/card-detect fields can change independently; any unexplained configuration difference blocks activation. The actual batch is exercised in QEMU with absent hardware. No physical aperture-size probing or activation is performed.

## Physical Gate A result (2026-11-28)
Both 256-byte ToPIC95 configuration snapshots match before/after. Slot 0 audit=0, slot 1 audit=4 (expected bus conflict), probe/scan/install=5, stop=0, resident=9 after unload. This qualifies only the observed discovery/unload configuration. Gate B remains blocked: root windows and occupied aperture lengths are not independently established. A pure slot-0 authorization validator now checks complete evidence, root containment, occupied range overlap and bus conflicts; it is not wired to activation. No fabricated range or BIOS E820 hole is sufficient authorization.

## Gate B evidence collector
Gate A and the pure authorization validator passed CI at 7939e0d (46109918860). PCIEVID.COM captures the full 256-byte PCI configuration for each responding function on buses 0–4. All functions are included intentionally to expose aliases; identical functions must not automatically be counted as independent devices. It restores the CF8 latch and never writes CFC, sizes BARs, powers sockets or enables DMA.

Cold boot without Ferric or other hardware drivers, run `PCIEVID > PCIEVID.TXT`, and preserve the output. No JLM is required. This supplements (does not replace) the existing BIOS ACPI and E820 captures. PCI config alone cannot establish BAR lengths or ACPI root resource windows. If firmware has no usable _CRS, independently obtained chipset/OS resource information will still be required. The activation gate remains false.

## Gate B physical PCI evidence (2026-11-28)
PCIEVID completed with 28 responding BDFs, 14 unique configuration images; the seven extra functions each of ALi audio and Trident graphics are apparent aliases. Actual BAR bases: M5451 BAR1 F7EFF000, 8255x BAR0 F7EFE000 and BAR2 F7EC0000, OHCI F7EBF000/F7EBE000, EHCI F7EBDF00, SD F7EBDC00; graphics FC000000/FBC00000/F8000000/F7FF8000. Graphics bridge memory window dword 20h FDF0F7F0 decodes F7F00000–FDFFFFFF inclusive. ALi AGP BAR F0000008 and BC=8 decode 64 MiB using Linux ali-agp.c. Both known windows are disjoint from proposed slot 0 ranges.

A capture-derived runtime fingerprint detects changed BARs, bridge routing and AGP size encoding. It does not authorize resources or prove absence of other devices. Intel 8255x flash BAR aperture varies by revision: the 128 KiB physical flash capacity is not automatically the PCI decode size; the family manual describes larger reservations on older parts. Do not infer all BAR lengths from a base. Still missing: independent host/root resource windows, verified occupied aperture extents (especially Ethernet flash), and chipset reserved regions. Linux PCI resource output from this exact machine would be valuable if feasible. No activation until complete. Sources: https://sources.debian.org/src/linux/6.1.4-1/drivers/char/agp/ali-agp.c ; https://www.intel.com/content/dam/doc/manual/8255x-10-100-mbps-ethernet-controller-software-dev-manual.pdf .

## Activation preflight and rollback tests
The experimental start entry now permits only slot 0 and requires both PCI audit and the exact capture fingerprint, followed by the independent resource evidence validator. Its root-window list remains empty and completeness false, so activation cannot proceed. The same occupied ranges and buses are passed into Session rather than empty slices. Mock tests cover successful attach/detach, consumer pinning, partial map/child failures and retry of failed rollback. Corrected graphics window length to 0x06100000 (inclusive end FDFFFFFF). These are software tests, not physical activation evidence.

## Gate C command interface (still gated)
CBSTART.COM invokes FD09 AX=0Bh BX=0 (only slot zero). Status 0 means ready, 1 invalid, 2 busy, 5 preflight or clean transaction failure, 6 incomplete independent authorization, 7 retained cleanup, 8 ABI error, 9 provider missing. CBSTOP.COM invokes AX=0Dh; 0 is stopped/already stopped, 2 is consumer pinned, 7 is retained cleanup. Stop ATH5K first, then CBSTOP; never force unload after status 7. No override exists and current evidence remains incomplete. QEMU absent-hardware tests exercise both commands. The DOS query destination is restricted to conventional RAM and cannot overlap the IVT/BDA.

## Gate B: conservative conventional BAR bounds
For a standards-compliant naturally aligned power-of-two PCI memory BAR, its maximum possible size is the lowest set bit of the nonzero base (not its measured size). Source: PCI binding to Open Firmware, PCI 2.1, https://www.devicetree.org/open-firmware/bindings/pci/pci2_1.pdf. With the captured exact base assignments:
| BAR | Conservative maximum |
|---|---|
| Audio F7EFF000 | 4 KiB |
| Ethernet F7EFE000 | 8 KiB |
| Ethernet flash F7EC0000 | 256 KiB |
| OHCI F7EBF000 / F7EBE000 | 4 KiB / 8 KiB |
| EHCI F7EBDF00 | 256 B |
| SD F7EBDC00 | 1 KiB |

None of these upper-bound intervals intersects the proposed slot 0 window or socket. The implementation checks the intervals separately from firmware authorization, rejects zero or unsupported BAR types, and tests an intentional overlap. This removes the need to write sizing patterns to these assigned conventional BARs for the narrow non-overlap question, assuming compliant devices. It does not cover hard-decoded ranges, unassigned BARs, proprietary chipset resources, or root forwarding. Root _CRS and motherboard reservations remain the real blocker; see https://docs.kernel.org/5.19/PCI/acpi-info.html. The previous BIOS reference identifies a 20,765-byte DSDT in ACPIHI.BIN at offset 0x110, but the raw binary was unavailable during this review; do not infer its evaluated _CRS from strings. Reuse that exact capture for offline AML disassembly, without repeating PCI captures. No activation or DMA gate changes.

## Gate B: firmware-derived root windows (BIOS 1.20)
The private owner's live ACPIHI.BIN at 0x110 and HIGHROM.BIN at 0x30110 contain an identical 20,765-byte DSDT, checksum zero, SHA-256 f1ff0461d9bcee3ba58ca7cdec09e98e05f4cb5ae88c99052ec4929d1375890a. Only decoded observations are recorded here, not OEM AML/ROM files. PCI0 (PNP0A03) has a static _CRS buffer with DWord memory producer descriptors at DSDT offsets 0x7B7, 0x7D1, 0x7EB; translation zero:
- 000A0000–000BFFFF (length 00020000)
- 000D8000–000DFFFF (length 00008000)
- 40100000–FEE9FFFF (length BEDA0000)

Both slot-zero candidate ranges lie in the high window. The profile now contains these windows and conservative endpoint bounds, AGP and graphics windows and the high ROM reservation. `check_known` validates supplied partial evidence separately from `check`, which still requires complete independent authorization. Tests cover containment, overlap and refusal on incomplete evidence.

SYSR._CRS contains static I/O reservations, not a memory map. MEM (PNP0C01) _CRS returns CRS_(1), which marshals arguments into firmware scratch storage, requests a firmware SMI operation and returns a variable-length resource buffer. The original memory snapshot's scratch words are zero; that is NOT a live evaluation of the method. Do not execute raw SMI calls in DOS or infer absence of reservations. Gate B still requires a trustworthy evaluated motherboard resource map and reconciliation with PCI assignments, ideally from an existing supported OS boot on this exact device. Activation and DMA remain disabled; no private firmware binary is redistributed.

## Gate B: DOS-native supplementary PnP BIOS evidence
Original LOWROM.BIN contains a valid 33-byte PnP BIOS 1.0 installation structure at F000:0280, real-mode entry F000:08DB, data selector 0000, OEM ID 9937F351, checksum sum zero. This enables a standard firmware node enumeration instead of manually issuing SMI commands. PNPEVID.COM only calls Get Number of System Device Nodes (0) and Get System Device Node (1) with Control=2 (static next-boot configuration). It requires plain real-mode DOS, matches the captured header and checks its checksum, limits node size to 8192 bytes, rejects bad counts/lengths/repeated handles, and checks buffer guards. It never requests current config, sets nodes, writes PCI configuration or enables CardBus. Old BIOS calls may still hang; run from cold boot with unsaved work closed, no Jemm/EMM386. This is a new diagnostic, not physical qualification. QEMU tests cover protected-mode and different-BIOS refusal only.

When CI succeeds, copy PNPEVID.COM, run `PNPEVID > PNPEVID.TXT`, and preserve the output. Status 00 means all reported boot nodes captured, 01 protected mode, 02 unsupported BIOS fingerprint, 03 invalid count/size, 04 firmware status error, 05 malformed/duplicate node or buffer guard failure, 06 insufficient stack space, 07 incomplete enumeration. Static PnP node data is supplementary to ACPI; missing motherboard memory nodes do not establish that MEM._CRS has no reservations. See PnP BIOS Specification 1.0A sections 4.4 and 4.5.1–2: https://www.osdever.net/documents/PNPBIOSSpecification-v1.0a.pdf .

## Linux fallback
If DOS PnP evidence is insufficient, temporarily boot a compatible 32-bit Linux on this exact machine without installing to disk. Run as root: `sh scripts/capture-linux-resources.sh > /tmp/FERRICRES.TXT`. Copy the report out before reboot and keep private. This script reports existing PNP/ACPI/PCI resource information and firmware identity without direct hardware writes, mounts or rescans. Linux itself may reassign BARs or initialize devices during boot; compare its DSDT checksum, reserved memory and PCI resources with the original DOS capture, and do not assume a missing PNP0C01 or masked range is zero. See https://www.kernel.org/doc/html/v6.5/PCI/acpi-info.html . Gate B completeness remains false and DMA remains disabled.

## Gate B: physical Linux evidence, fixed slot-zero authorization (2026-11-28)
Supersedes the earlier incomplete-evidence statements. The owner supplied RESMAP.TXT from Tiny Core Linux 6.18.35 i686, BIOS 1.20 07/25/2002 and the same DSDT address and length. PNP0C01 evaluated seven motherboard memory declarations: 00000000–0009FFFF, 000E0000–000EFFFF, 000F0000–000FFFFF, 00100000–0EFEFFFF, 0EFF0000–0EFFFFFF, 0F000000–0FFFFFFF, FFE00000–FFFFFFFF. All are excluded from the fixed high-root candidate, including declarations Linux could not insert because of overlapping reservations. PNP0C02 contains I/O only. Linux measured the same existing endpoint bases as the cold DOS inventory: audio 4 KiB, 8255x registers 4 KiB and flash 128 KiB, each OHCI 4 KiB, EHCI 256 B, SD 512 B, AGP aperture 64 MiB; graphics bridge 97 MiB. ToPIC95 socket 4 KiB and AR2413 BAR 64 KiB. Linux detected 168C:001A on bus 02, including a removal/reinsertion, but used E820-based placement (socket 10000000, child 18000000), explicitly ignoring ACPI host bridge windows. This is not proof of the proposed DOS addresses. DOS retains F7E00000–F7E00FFF and F7D00000–F7DFFFFF inside the independently decoded high PCI0._CRS window and disjoint from all measured and conservative bounds. Do not reuse Linux's relocated bridge windows or buses.

The new narrow authorization requires the exact fixed slot-zero resource proposal, evaluated PNP exclusions, high ACPI containment, measured occupied intervals, conservative bounds, and an exact live inventory of all 28 responding functions on buses 0–4 (including aliases), rejecting any changed or unexpected function. It checks command, class, header, BARs, bridge windows/buses, and AGP aperture encoding. It is an opt-in experiment only on the owner's confirmed SS2000M BIOS 1.20 after cold DOS boot; the PCI signature is not a universal BIOS identity test. No automatic activation, no slot one, no DMA enable. Active bridge and child must both read command bits 0..2 as memory-only (2); failure enters rollback and retains claims if cleanup fails. Tests cover measured-vs-conservative bounds, altered BAR, unexpected function and alias relocation, fixed proposal refusal and incomplete evidence refusal in generic validator.

### First physical Gate C test (no ATH5K, no DMA)
Use only an artifact built from this exact source after CI success. Cold boot on the same BIOS/device, close unsaved work, do not load integrated FERRIC.JLM or any CardBus/network driver. Insert the known AR2413 in slot zero before starting and do not remove it during the test. From a separate test directory:
```bat
CBPROBE > CBPRE.TXT
JLOAD FRES.JLM
JLOAD CARDBUS.JLM
CBSTART
```
Only if CBSTART returns status 0, capture `CBPROBE > CBACTIVE.TXT`. Expected bridge command low bits 2, socket BAR F7E00000, secondary bus 02, child window F7D00000, card 168C:001A. No ATH5K, ATHSCAN, ATHINIT, or packet driver in this first test. Then run `CBSTOP`; only on status 0 unload CARDBUS.JLM and FRES.JLM, and run `CBPROBE > CBPOST.TXT`. If CBSTART returns 5/6, save output and do not proceed with probing; CBSTOP should return 0 before unloading. If either returns 7, do not force unload or retry activation; record output and safely cold reboot. Other nonzero statuses are also stop conditions. Compare pre/post PCI configuration and collect screen status. Firmware boot command 7 is restored only after child quiescence, socket power off and original unassigned bridge config verified; this does not authorize operational DMA. Gate C remains physically unqualified until these results are reviewed.

## Physical C1–C3 PASS; C4 diagnostic follow-up (2026-11-29)
Owner confirmed CBSTART=0, CBSTOP=0 on 03d73a6, bridge captures before/after identical, active bridge and 168C:001A command 0002. Active inventory also exposes 02:00.1 168C:FF96, class 070002, command 0000, BAR0=1. No independent proof of its purpose; leave untouched and require its decode/master bits clear before acquisition. Both functions disappear after shutdown. C4 original ATHDIAG probe=8 stage=2 stop=0. Compared with integrated ath5k.rs: integrated code had a bounded SREV self-heal reasserting BAR and command; standalone lacks this. Do not copy recovery blindly; first observe the failure precisely.

New ATHDIAG retains old 44-byte query, repurposes reserved byte 35 as failed checkpoint (0=none/success, 1=SREV, 2=first wake, 3=assert reset, 4=second wake, 5=release reset, 6=retry fix, 7=PHY, 8–12=EEPROM magic/version/header/misc5/regdomain, 13=MAC or identity validation). Separate AX=0F returns 44-byte version-1 trace (11 little-endian dwords: version, initial SLEEP_CTL, PCICFG, RESET_CTL, last read offset/value, last write offset/value, failed timer ms, read count, write count). Hex lines preserve all values; no privileged linear addresses. Old packet installation attempt removed from ATHDIAG, ATHINIT remains gated. No new self-heal, DMA or radio enable. Capture ATHDIAG.TXT and PCIEVID before and after ATHDIAG while bridge stays active, then CBSTOP and baseline. Status 7 means do not force unload. No physical acceptance claim for C4 yet.

## C4 physical failure and integrated reference comparison (2026-11-29)
The updated standalone diagnostic returned probe=8, stage=2, checkpoint=1, SREV=FFFFFFFF, last read offset 4020/value FFFFFFFF, one traced read, zero writes and zero timer failures; stop=0. Active PCI captures before/after the probe retain the same slot-zero bridge window and BAR F7E00000, child BAR F7D00000, bridge/child command 0002 and sibling command 0000. No observed PCI reset/configuration loss; the failure precedes chipset reset. The three initial trace register fields were sentinel values, not actual reads on this failure path.
The owner's separate working integrated reference has bridge command 0007, child command 0006, bridge/child latency A8, child cache line 08, same slot-zero BARs/window, and configured second socket. ATHDIAG bridges=9/resident=9 is expected because integrated providers do not expose the standalone DDB IDs. Do not interpret this as integrated hardware failure. Historical physical-pass integrated source 30094b0 uses the same PageReserve/PageCommitPhys service numbers, PR_SYSTEM, PC_MMIO_FLAGS=40120000 and physical-page calculation as the standalone Atheros mapper. Both use the same ExCA register offsets and 100 ms post-reset wait; the standalone has extra power checks. No evidence yet justifies enabling bus mastering, configuring the second slot or copying the late-reset self-heal. Next build samples initial SLEEP_CTL, PCICFG and RESET_CTL even on invalid SREV; these are ancillary reads outside the probe operation counters. ABI unchanged; no privileged address disclosure. All-ones observations across these registers favor a general MMIO access/forwarding problem but do not prove its location. Preserve DMA gate and rollback. Physical C4 remains unqualified.

### C4.3 independent SREV page mapping
Hardware result 914f0d7 confirmed trace v2, PCI timing A808, D0, and four all-ones MMIO reads. No card/bridge PCI changes during ATHDIAG; host bridge 00:00.00 dwords 68h and F0h changed, significance unknown. New FD0A AX=10h returns separate 16-byte mapping record (version 1, status, original SREV, independently mapped SREV), printed as map_hex. Status 0 not attempted, 1 mapping failed, 2 read and unmapped, 3 cleanup retained. Only if normal SREV invalid, map BAR+4000h as one page and read offset 20h, then unmap; preserve the original trace ABI and refuse to proceed on retained cleanup. No raw linear addresses or additional MMIO writes, no DMA enable. A second invalid read cannot distinguish hardware forwarding from a common mapping-service fault; a valid second read strongly implicates the multi-page mapping path. No physical qualification yet.

### C4.3 physical result — both SREV mappings unreadable; restoration gate retained

See [hardware qualification handoff](hardware-results/c43-mmio/HANDOFF.md). Source c88d94d, CI #81, physical run 46304760317. Map v1 status 2, both SREV FFFFFFFF, probe=8 stage=2 stop=0, CBSTART/CBSTOP=0; all modules unloaded and CardBus baseline identical. Residual ALi chipset PCI changes at 00:00.00 offsets 68/D4 and 00:07.00 offset 80 failed the strict final comparison, so physical interlock remains. No claim of full restoration or chipset initialization. Investigate read-only; no retry or DMA.

### C4.4/C4.4a characterization and recovery
Private controller physical run 46306557182 passed ten full PCI snapshots without standalone drivers loaded. Observed within-session XOR masks: M1644 00:00.00 ID 164410B9 68h=00002000, D4h=00000100, F0h=03008000; M1533 00:07.00 ID 153310B9 80h=00100000. No other register differences observed. Controller commit 05bf1ee permits only these masks on the exact identities/BDFs; all other bits, device inventory and exact CardBus snapshots remain strict. Recovery run 46306891406 passed all 21 offline tests and post-reboot verification; original interlock archived and C4.3 artifact marked non-repeatable. This does not retroactively establish exact pre-reboot cleanup or chipset function; SREV remains unreadable, DMA locked. Next C4.5: read-only positive control of common Jemm mapping service using an independently verified, safe register and physical resource on this machine. Avoid reads of unknown registers, live NIC access with side effects, and any writes to chipset configuration.

### C4.5 — MMIO positive control (implementation)
Read the NEC USB OHCI HcRevision register at 00:0C.00 BAR0 F7EBF000 + 0 on this exact SS2000M. The OpenHCI 1.0a specification defines this register as read-only; revision low byte 10h, optional legacy bit 8. Live PCI ID 1033:0035, class/revision 0C031041, command 0006, exact BAR, PM capability and D0 required. No PCI data or MMIO writes, no NIC access, no CardBus start or DMA. FD0A AX=11h uses the same ath_map/ath_unmap as SREV, maps one page and returns eight dwords (version, status, PCI ID, command/status, class/revision, BAR, PMCSR, HcRevision). Status 0 readable conforming, 2 busy, 5 identity/power refusal, 6 map failed, 7 cleanup retained, 8 unexpected revision. Mapping is retained in resident state on unmap failure and blocks unload unless release succeeds. MMIOCTRL.COM prints the record. QEMU negative gate and host mocks precede physical execution. A positive read establishes the shared mapping path works for this root PCI device, not necessarily for CardBus or every physical address.

### C4.5 — physical result (PASS)
Green build 87 (61ae68694adb80e832d19271b3a8c1fab75bf72c), source run 46310105417, artifact 15329228746. Private physical run 46310752834 passed 23 offline tests and verified source artifact, isolated staging, resident loads without CardBus start, fixed OHCI read, unload and restoration. MMIOCTRL status 0, HcRevision 00000010, classification root-mmio-readable. Evidence artifact 15329597021. Common Jemm ath_map/ath_unmap works for the tested root PCI OHCI page; not proof of all physical mappings or CardBus forwarding. C4.3 AR2413 SREV remained FFFFFFFF using both full and single-page mappings. Next compare integrated working and standalone bridge setup, resource windows, power/reset and PCI command ordering without enabling DMA or speculative register writes.

### C4.6 / C4.7 candidate A — restore integrated bridge timing
Compared ferric-dos integrated reference 30094b0 crates/gate1-svc/src/cardbus.rs with standalone config.rs, child.rs, power.rs and physical C4 PCIACT.TXT. Integrated code sets bridge 0Ch low word A808 and 18h high byte B0; standalone C4 measured 00:11.00 0Ch=00824000, 18h=00020200 despite child timing A808. BAR/window assignments identical. Candidate A changes only these bridge timing fields, with original 0Ch now included in snapshot, full 18h and low 0Ch readback gates and restoration. Keep memory-only decode, reset sequencing, posted-write disable, slot 1 untouched and DMA disabled; no copying integrated command 0007/0006. This is a hypothesis, not demonstrated root cause. Other differences: integrated ExCA byte writes have readback; standalone lacks it; integrated uses different power-off order and timing; integrated initializes both bridges; integrated preserves POSTEN on rev32 but standalone clears it (C4 active value already zero). Do not combine those changes with candidate A. Next physical adapter must pin green artifact, assert bridge low 0Ch=A808 and 18h=B0020200 before ATHDIAG, collect before/active/post/final snapshots, enforce C4.4 restoration masks, and stop on any failed readback. No DMA or socket 1 activation.

### C4.7a — failure telemetry
Physical C4.7 attempt 2 (46312362000) stopped at CBSTART; no ATHDIAG. Recovery 46313758236 passed and archived the interlock. Keep the candidate timing requirements unchanged until evidence identifies the cause. Add FD09 AX=0Eh read-only 24-byte start trace (six little-endian dwords: version 1, phase, original status, bridge 0Ch, 18h, 04h captured immediately after stage and before rollback). Phase 0 invalid/busy, 1 lease, 2 snapshot, 3 stage/readback, 4 mapping, 5 power, 6 child, 7 ready, 10 audit, 11 fingerprint, 12 authorization. Unavailable register samples FFFFFFFF. CBSTART prints trace_hex after existing status line and retains original DOS exit. No new hardware writes or gate relaxation. Next adapter must preserve nonzero status evidence and use recovered PCI baseline; no automatic physical retry if cleanup uncertain.

### C4.7c — exact observed timing pair
Accept 0082A800 / 00020200 only for the exact original rev32 slot-zero boot configuration and fixed resource proposal. Retain requested pair as normal case. No general writable mask inference; no changed writes or rollback. Test mock masked timing, alternate revision/profile and ignored writes. Controller must validate same active pair and still compare final restoration against actual pre-capture. Physical test remains blocked pending owner-confirmed reboot and recovery.

## Current checkpoint — C4.7c physical transaction passed; SREV still unreadable

2026-11-29. Source build #92 run 46317052271, commit a0f2f4ffeca26cf9cf88eb26683c5cedc32a5fec, artifact 15332546163, ZIP SHA256 bf5e9dfca563c4a3a356258989d9d7ad052236218d93ec2e3c13c743de60f6e0. Controller commit bc089c873cf3c165b64e29055ab0c87fe3d0ad08; physical run 46317431791 passed, evidence artifact 15332746151 (12021 bytes). Actual physical CBSTART trace phase 7 status 0, timing 0082A800, buses 00020200, command 04900000 (pre-rollback/staging sample, not active command). Active bridge and card passed memory-only checks. ATHDIAG probe 8 stage 2; both full and independent 4K SREV reads FFFFFFFF, map status 2, no MMIO writes. CBSTOP and reverse unload succeeded; CB and full PCI restoration verified under existing dynamic-bit policy. Interlock removed; exact artifact marked complete. 32 offline tests passed. No reboot needed.

Next: compare integrated known-working socket/reset/ExCA sequencing and bridge forwarding against standalone. Prefer read-only active socket/bridge/child evidence first, then one narrowly scoped change per candidate. Do not enable bus mastering, change slot 1 or install packet driver. Root OHCI positive control already passed. No evidence that timing correction alone restores MMIO. Owner authorized controlled AgentD reboot but boot profile routing still requires qualification; no uncontrolled retry. C4.7a recovery 46316607169 passed (artifact 15331129423).


### C4.8a — ExCA byte write serialization
C4.8a candidate: single change to standalone ExCA byte-write ordering (same-address volatile byte read immediately following each write, matching historical integrated Ferric 30094b0 exca_w8). No new writes, no changes to ExCA offsets/order, reset, voltage, bridge configuration, waits, DMA or cleanup gates. This tests posted-write completion, not register writability. Source CI and one pinned C4.8a physical diagnostic required. Compare SREV and full restoration to C4.7c; if unchanged, isolate next variable. Do not repeat previous artifact.

## Current checkpoint — C4.8a complete; C4.8b candidate

C4.8a real hardware run 46322357776 (controller 940ff2691c07cefe25fc13cdf363e09ebf7e5a29), source build #94 46317920397 at 5f77a35fb7c0dc666415b823d2cd64408c89034b, archive 15333170563, evidence 15334970510. 34 offline tests, verified artifact, CBSTART phase 7 status 0 (0082A800/00020200/04900000 staging sample), ATHDIAG probe 8 stage 2 both mappings FFFFFFFF, no MMIO writes. CBSTOP and reverse unload succeeded; final restoration verified; interlock cleared. No reboot needed. Earlier C4.8a failures were coordinator preactivation errors, not hardware.

C4.8b isolates post-reset settling interval 100→500 ms before child PCI setup, leaving all existing rail-good, reset, 3.3V voltage, rollback, bridge timing, ExCA ordering and DMA gates unchanged. Historical integrated code uses nominal 100 ms but different PIT arithmetic; this is a conservative timing hypothesis, not a proven match or fix. Added host regression asserting exact delay sequence and unchanged cleanup. Await green source CI and new pinned physical order requiring C4.8a verified cleanup. If SREV still FFFFFFFF, investigate initial reset/ExCA sequence or host bridge forwarding, one variable per experiment.

