# C4 — AGENTD Hardware Qualification: PCI Timing (CardBus / ATH5K)

Executed 2026-11-29 by the local hardware execution agent via AGENTD,
per the C4 qualification work order. All hardware operations ran over
AGENTD EXEC from LAZYDOG; no command was run at the machine's console,
nothing was retried, and no driver source was modified.

## Build under test

- Repository: kevsthabest/ferric-drivers
- Branch: `stage-i/modularization-foundation`
- Commit: `16132393107bf9d885342cdecfb9f6169a084619`
- CI run: 46230388602 (conclusion: success; headSha and headBranch
  verified against the order before download)
- Artifact: 15296644844, name
  `ferric-drivers-b303549be84dc1cef4933b77c03c2e952160cca6`, 244,624 B
- Artifact zip SHA-256:
  `216de37a82afe50618f4d611a27874a4d6278ac2459dd47e4da5db70e15ae071`
- The CI artifact was used as-is; nothing was rebuilt locally.

Staged files (SHA-256 of the artifact copies; each was re-verified
on-machine with AGENTD HASH after PUT — all matched):

| File | SHA-256 |
| --- | --- |
| FRES.JLM | `443fb364894f94e5a999977c564f19c995ac2b6367bab00066c640c3d38fdb78` |
| CARDBUS.JLM | `f9058c4aa680ec84c8a0dff5384c70971294a44fe52f77137f1c508d1345367a` |
| ATH5K.JLM | `e3c3f0bd0de25c95126432e486b140e3b2339056986220d688eed784d855a833` |
| CBSTART.COM | `4aa252ec8da06cd3811b62a49ea126ca666b7ea05517c4448fafd05118f15c85` |
| CBSTOP.COM | `f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8` |
| CBPROBE.COM | `cb91e1811fb4668896bb3998592cf44f0d9a7fc75185f239396bc7f508510997` |
| ATHDIAG.COM | `b585ea829e9f537fdda4a583dc68b067eb9aeab910ad9f9c8602e88ac0ecf1aa` |
| PCIEVID.COM | `b3553a8dca1fc5e888e72e4305c7cd5e48ad0808bbeb6dee941bec917e0ff478` |

ATHINIT.COM, ATHSCAN.COM and ATHCONN.COM exist in the artifact but
were deliberately **not staged** to the machine.

## Environment

- Machine: Toshiba DynaBook SS 2000M (ToPIC95 CardBus bridges,
  Atheros AR2413 card 168C:001A in slot 0).
- AGENTD 0.4 (HELLO-verified), port 8023, daemon at 192.168.2.209.
- **Boot profile 5 confirmed** before staging: the daemon session's
  environment shows `CONFIG=5`, `PATH=C:\;C:\STACK;C:\FREEDOS\BIN`,
  no BLASTER variable and no Ferric paths — the wired-only profile
  that loads no integrated Ferric and no Wi-Fi. (An earlier check
  found the machine in profile 4; the run waited for a reboot to
  profile 5 rather than proceeding.)
- No integrated Ferric or conflicting CardBus driver resident:
  profile 5 loads none by construction, and the baseline CBPROBE
  capture shows both bridges in their firmware state (command 0007,
  BAR0 unassigned, no secondary-bus programming).
- Isolated test directory: `C:\C4TEST`. The integrated Ferric
  installation was not touched. `C:\JLOAD.EXE` (8,076 B) was already
  present and on the profile-5 PATH, so it was not staged.
- The wired management interface stayed up for the entire run; every
  step below was driven over it.

## Commands executed and results

Each command ran individually via AGENTD EXEC; output and exit code
were checked before advancing. All exit codes were 0 unless noted.

| # | Command | Result |
| --- | --- | --- |
| 1 | `CBPROBE > CBPRE.TXT` | exit 0; baseline captured (2,911 B) |
| 2 | `PCIEVID > PCIPRE.TXT` | exit 0; baseline captured (18,925 B) |
| 3 | `JLOAD FRES.JLM` | "loaded successfully", exit 0 |
| 4 | `JLOAD CARDBUS.JLM` | "loaded successfully", exit 0 |
| 5 | `CBSTART` | `CBSTART: status=0`, exit 0 — gate satisfied |
| 6 | `JLOAD ATH5K.JLM` | "loaded successfully", exit 0 |
| 7 | `CBPROBE > CBACTIVE.TXT` | exit 0 (2,911 B) |
| 8 | `PCIEVID > PCIACT.TXT` | exit 0 (20,273 B) |
| 9 | `ATHDIAG > ATHDIAG.TXT` | exit 0 (372 B); inspected before proceeding |
| 10 | `PCIEVID > PCIPOST.TXT` | exit 0 (20,273 B) |
| 11 | `CBSTOP` | `CBSTOP: status=0`, exit 0 — gate satisfied |
| 12 | `JLOAD -u ATH5K.JLM` | "unloaded successfully", exit 0 |
| 13 | `JLOAD -u CARDBUS.JLM` | "unloaded successfully", exit 0 |
| 14 | `JLOAD -u FRES.JLM` | "unloaded successfully", exit 0 |
| 15 | `CBPROBE > CBPOST.TXT` | exit 0 (2,911 B) |
| 16 | `PCIEVID > PCIFINAL.TXT` | exit 0 (18,925 B) |

Unload used the documented `JLOAD -u <module>` syntax (as in the
artifact's own WIFIGATE.BAT), in reverse dependency order, only
after CBSTOP reported status 0. No ATHINIT, ATHSCAN or ATHCONN was
run at any point; slot 1 was not activated (see below); DMA and bus
mastering were never enabled (the card's PCI command stayed 0002 —
memory space only, bus-master bit clear).

## ATHDIAG decode

Raw capture (ATHDIAG.TXT):

```
ATHDIAG: bridges=2
ATHDIAG: audit=3
ATHDIAG: audit=0
ATHDIAG: resident=0
ATHDIAG: probe=8
ATHDIAG: stage=2
ATHDIAG: stub_bytes=358
ATHDIAG: info_hex=010200008C161A000000D0F700000000FFFFFFFF000000000000000000000000000000010000000000000000
ATHDIAG: trace_hex=02000000FFFFFFFFFFFFFFFFFFFFFFFF20400000FFFFFFFFFFFFFFFFFFFFFFFF000000000100000000000000
ATHDIAG: stop=0
```

info_hex decoded (44 bytes, little-endian dwords):

- [0] `0x00000201` — struct version 1, bus 2 (byte fields)
- [1] `0x001A168C` — card ID 168C:001A
- [2] `0xF7D00000` — child window base
- [4] `0xFFFFFFFF` — the SREV read slot: all-ones, i.e. the read failed
- remaining dwords 0 except [8] `0x01000000`

trace_hex decoded (44 bytes, 11 dwords, per the version-1 trace
layout: version, initial SLEEP_CTL, PCICFG, RESET_CTL, last read
offset, last read value, last write offset, last write value, failed
timer ms, read count, write count):

- [0] `0x00000002` — trace version (hex prefix `02000000` as printed)
- [1] SLEEP_CTL `0xFFFFFFFF`, [2] PCICFG `0xFFFFFFFF`,
  [3] RESET_CTL `0xFFFFFFFF` — register reads returned all-ones
- [4] last read offset `0x00004020` — the AR5K SREV register
  (drivers' `AR5K_SREV = 0x4020`)
- [5] last read value `0xFFFFFFFF` — **the SREV read failed**
- [6]/[7] last write offset/value `0xFFFFFFFF` (none)
- [8] failed timer 0 ms, [9] **read count 1**, [10] **write count 0**

ATHDIAG attempted exactly one register read (SREV) and made **no
register writes**. Per the work order, a failed SREV read is a valid
diagnostic result; the successful execution of ATHDIAG is **not** a
successful chipset initialization, and none is claimed here.

Expected-results scorecard:

| Expectation | Observed | Verdict |
| --- | --- | --- |
| CBSTART status 0 | status=0, exit 0 | PASS |
| ATHDIAG bridges 2 | 2 | PASS |
| ATHDIAG resident 0 | 0 | PASS |
| Trace hex prefix 02000000 | 02000000 | PASS |
| Atheros cache line size 08 | 08 (PCIACT, 02:00.00 offset 0x0C byte 0) | PASS |
| Atheros latency timer A8 | A8 (offset 0x0C byte 1) | PASS |
| Atheros PCI command 0002 | 0002 (offset 0x04; bus-master bit clear) | PASS |
| Desired silicon revision 00000078 | read at 0x4020 returned FFFFFFFF | NOT OBSERVED — failed read; valid diagnostic result per the order |
| ATHDIAG stop 0 | 0 | PASS |
| CBSTOP status 0 | status=0, exit 0 | PASS |
| Bridge baseline restored | CBPOST byte-identical to CBPRE | PASS |

Also observed, with no expectation set in the order, recorded
verbatim for the coordinator: `audit=3` and `audit=0` (the two audit
lines), `probe=8`, `stage=2`, `stub_bytes=358`, card PCI revision ID
01, card BAR0 F7D00000, card interrupt line 0Bh.

## PCI configuration differences

Captures: PCIPRE (baseline) → PCIACT (bridge started, ATH5K loaded)
→ PCIPOST (after ATHDIAG) → PCIFINAL (after CBSTOP + unloads).
PCIEVID is read-only (`readonly=1` in its header).

**Baseline → active.** Bridge fn=0 (00:11.00, ToPIC95) was programmed
by CBSTART: command 0007→0002, BAR0 00000000→F7E00000, bus registers
00030300→00020200 with child window base F7D00000, memory windows
F7DFF000 / FFFFF000 and F7FFF000-range values in the 0x20 row,
interrupt line FF→0B, socket control present (scr=1 in CBPROBE).
The Atheros card appeared at 02:00.00: `001A168C 02900002 02000001
0000A808`, BAR0 F7D00000 — config space fully readable. Bridge fn=1
(00:11.01) was **not** started: command, BAR0 and bus registers
unchanged; only its offset-0x40 dword changed (000003E1→00000001)
during the active window and reverted afterwards. Reads of the
absent functions 02:00.01–.07 returned shadow/garbage IDs (e.g.
FF96168C) — normal CardBus config behaviour for nonexistent
functions. One dword in the ALi host bridge (00:00.00 offset 0xD4)
toggled 1E565000→1E565100 for the duration of the active window.

**Active → post-ATHDIAG.** No change to the CardBus bridge or the
card whatsoever. The only deltas are two dwords in the ALi host
bridge (00:00.00): offset 0x64-area dword (row 60, third dword)
9102886F→9102A86F, and offset 0xF0 dword 3E000000→3D000000. ATHDIAG
itself made no PCI configuration changes and no card register
writes (trace write count 0).

**Post → final (cleanup).** All bridge programming reverted: bus 02
no longer enumerates (PCIFINAL is the same size and device set as
PCIPRE), bridge fn=0 is back to command 0007 / BAR0 unassigned, and
the 0xD4 host-bridge dword returned to 1E565000. **Residual deltas
vs baseline: exactly the two host-bridge dwords above** (00:00.00
offset 0x64-area and 0xF0), which changed during the ATHDIAG window
and persisted. They are in the ALi host bridge — not the CardBus
bridge and not the card — and are recorded here verbatim rather
than explained; the coordinator can judge whether they are volatile
chipset state. The 256-byte ToPIC95 snapshots in CBPROBE are
byte-identical before and after (CBPRE.TXT and CBPOST.TXT have the
same SHA-256, `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50`),
which is the work order's "bridge baseline restored" criterion.

Capture hashes:

| Capture | SHA-256 |
| --- | --- |
| CBPRE.TXT | `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50` |
| PCIPRE.TXT | `edd3dd48e4def097b69d85b351fee1dfbc9162ba8bdcfa78325c080da71789a9` |
| CBACTIVE.TXT | `e33bcf217955d9c33e28d81382765849c76d43d3f9412cd962d95cb965f8ce20` |
| PCIACT.TXT | `929e9068f4c1d97b487586c8b2c966d4148e29b1dff535530c526489431b7c92` |
| ATHDIAG.TXT | `cd64c10b0d1e295a1947d46bcb321ae80c099f450d0c546409fd4be4608d1e35` |
| PCIPOST.TXT | `741adbb18511ad6661f160c2c699f7a37dfbeb2049f8aff48079e9f7c2edb343` |
| CBPOST.TXT | `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50` |
| PCIFINAL.TXT | `5a36412a401ee6f3c97accb255248f9c11ba423ec37d2970f5144a2b8fbb4dfb` |

## Cleanup and restoration

CBSTOP returned status 0; ATH5K, CARDBUS and FRES were then unloaded
in reverse dependency order, each reporting "unloaded
successfully". No retained-cleanup status (7) occurred, so no
force-unload question arose. Final state verified by CBPOST (bridge
snapshots identical to baseline) and PCIFINAL (device set identical
to baseline; two host-bridge dwords differ as documented above).
The daemon and the wired interface remained reachable throughout —
the retrievals in this bundle were made over AGENTD after cleanup.

## Failures and unexpected behaviour

- **SREV read failed** (FFFFFFFF at 0x4020; SLEEP_CTL / PCICFG /
  RESET_CTL snapshots also all-ones). The card's PCI *configuration*
  space reads perfectly (ID, command, cache line, latency, BAR all
  as expected) while its register window does not respond — the
  diagnostic picture this qualification exists to capture. Valid
  diagnostic result per the work order; not a chipset-init success.
- Two ALi host-bridge dwords (00:00.00) differ from baseline after
  the run, as documented under PCI differences. The CardBus bridge
  baseline itself is restored byte-for-byte.
- Nothing else: no nonzero exit codes, no daemon interruption, no
  retries, no unexpected output from any step.
