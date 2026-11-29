# C4.3 — Physical independent SREV mapping (2026-11-29)

## Provenance

- Source commit `c88d94dd84fd35946f74f0670855aacdc1932bb4` (Ferric-Drivers CI #81, run 46302924184, success).
- Artifact 15326314530, ZIP SHA-256 `337938598ccd3fe3bb8ddcd8863f937844fd5fe66913d939070f75794866b887`.
- Private hardware coordinator: dynabook-agentd, qualification run 46304760317 attempt 1, controller commit 9897d81f5e7175e822c4ff110fb17eb4a57c2141. Evidence artifact 15327223725, ZIP SHA-256 `8e1bcc0db80be4acd96fccf17bd32573745afb0ca29c640e3fbe6a1d65e8502b`. Raw capture archive retained in the private controller. No credentials or local network addresses in this report.
- 15 offline tests passed; source artifact and eight allowlisted binaries verified before transfer; remote HASH verified for every file. Wired profile 5; isolated staging; exact prior firmware baseline and device set confirmed.

## Physical observations

All 18 AGENTD EXEC jobs completed with exit 0. CBSTART=0, ATHDIAG stop=0, CBSTOP=0. All three JLMs reported unloaded successfully in reverse dependency order. No DMA, slot 1 activation, packet installation, scan, connection or reboot requested. Management stayed reachable.

`map_hex=0100000002000000FFFFFFFFFFFFFFFF`: four little-endian u32 fields: version 1, status 2 (separate page read and unmapped), full mapping SREV FFFFFFFF, independent single-page SREV FFFFFFFF. Probe=8, stage=2. Trace v2 shows initial control registers all FFFFFFFF, last read 4020/FFFFFFFF, one counted probe read, zero writes and no timer failure. This is valid diagnostic execution, not successful chipset initialization. The result weakens the hypothesis of a fault exclusive to the multi-page mapping, but does not eliminate shared Jemm mapping semantics, cache/physical mapping attributes, bridge forwarding, chipset configuration or socket/power sequencing.

## Restoration and interlock

CBPRE/CBPOST byte-identical, PCI device sets restored, bridge and card configuration identical active/post. Both actual baseline captures exactly match previous C4 baseline. However, the final comparison detected new residual chipset configuration changes; the workflow failed closed at PCIFINAL and retained its persistent interlock. Do not automatically retry, clear the lock or treat full cleanup as qualified.

| BDF / PCI ID | Dword offset | Pre | Final | XOR |
|---|---|---|---|---|
| 00:00.00 / 10B9:1644 | 68 | 9102886F | 9102A86F | 00002000 |
| 00:00.00 / 10B9:1644 | D4 | 1E565000 | 1E565100 | 00000100 |
| 00:07.00 / 10B9:1533 | 80 | 01230009 | 01330009 | 00100000 |

Additional active -> post-ATHDIAG host bridge changes: D4 1E565100 -> 1E565000; F0 3E000000 -> 3E008000. No CardBus/child deltas across this interval. The meanings of these chipset bits are unverified. No blind register writes or expanding a volatile-register allowlist without evidence. Manual confirmation of safe hardware recovery and baseline is required before clearing the interlock. No new physical test until that gate.

| Capture | SHA-256 |
|---|---|
| CBPRE.TXT / CBPOST.TXT | e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50 |
| PCIPRE.TXT | edd3dd48e4def097b69d85b351fee1dfbc9162ba8bdcfa78325c080da71789a9 |
| CBACTIVE.TXT | e33bcf217955d9c33e28d81382765849c76d43d3f9412cd962d95cb965f8ce20 |
| PCIACT.TXT | 463f295f844cc2d5c85e5772080bede5768d36c0c9f8e2422a8de5655ce88d4d |
| ATHDIAG.TXT | 2b2517778498853a0ff12eaa5057cdbc4d0bd30eb6fe28e7cb7cb764259c926c |
| PCIPOST.TXT | 9220935f1cc63ee41b168b7eb1babbe55f5a7680c39984cffebd1761f5be0ae7 |
| PCIFINAL.TXT | a5e819c3fa7ed7556b43d4c57a8ab3d44e9f25b85f1ac4f712a700566d17e505 |

Next: read-only analysis of ALi M1644 host bridge and M1533 ISA bridge register documentation, ToPIC95 forwarding and common Jemm mapping path. Keep C5 DMA locked.
