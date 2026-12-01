# CRASHLOG design note — V86-chain exception recorder

Implementation basis for `crates/crashlog/`. The functional spec lives in
the freeze-investigation evidence pack (`CRASHLOG-SPEC.md`); this note
records the design as revised by source verification, and the decisions
the build itself had to make where the spec left room. Where the two
disagree, this note and the verification report govern.

## Basis (Decision, 2026-11-30)

The recorder is built on the revised basis ruled after verification:

- **Hook: JLOAD's V86 unhandled-fault chain** (`pV86Faults`, Jemm v5.87
  `src/JEMM32.ASM:1321`; per-fault-number chains via the `Hook_V86_Fault`
  VMM service, service 21). The spec's original hook — the service-table
  control proc — was refuted by the Jemm source: its only call sites are
  device-reboot notifications, and the exception path contains no
  call-out. The INT 68h debugger interface was likewise refuted as a
  frame source. Full evidence: `docs/crashlog-verification.md`
  (branch `docs/crashlog-verification`, commit `0d609fa`).
- **Coverage: V86-mode faults only**, including the exception-0C
  packet-handler class (the borrowed-stack crashes fault in V86
  context, so they arrive at this chain).
- **Documented gap: DPMI-client faults and ring-0 faults are not
  recorded.** Jemm v5.87 has no protected-mode application fault
  support (`Hook_PM_Fault` is an empty stub) and ring-0 faults dispatch
  straight to the display with no hook call. The exception-06 class
  observed in a DPMI client is therefore invisible to this recorder.
  This is a structural property of the pinned Jemm build, stated here
  and in the reader's output header so no future evidence session
  mistakes a missing record for a missing crash.

## Chain discipline (load-bearing)

In the V86 chain a hook has exactly two exits: chain to the previous
handler with all registers preserved, or RET — and RET means "handled",
which resumes execution at the faulting instruction. A recorder that
RETs swallows every fault it records. Therefore:

- The recorder **records, then chains to the previous handler,
  unconditionally** — on the success path, on every internal failure
  path (disk error, unconfigured, disarmed), and when a nested fault
  finds the reentrancy guard set. There is no code path from a hook
  entry to a RET.
- All registers and flags are restored before the chain jump, so the
  next handler and the monitor's default handler see the exact state
  the monitor presented.
- The reentrancy guard is set before recording starts and cleared only
  after it ends. If the recorder itself faults mid-record, the nested
  fault's hook sees the guard, chains immediately, and the monitor's
  stock behaviour proceeds; the recorder stays inert for the rest of
  the session rather than risking a second fault. A crash handler that
  can crash the crash path is worse than none (spec §2.3).

One mechanics correction the build itself produced: the dword before
each hook proc is a **pointer cell** — it holds the address of a
previous-handler variable, and `Hook_V86_Fault` writes the displaced
handler into that variable (VMM.ASM; gate1-svc's chain hooks document
the same contract). The verification report's phrasing, that the cell
at [ESI-4] "receives the previous handler", reads naturally as the
cell being the storage, and the first build implemented exactly that:
the service wrote the displaced handler to linear address 0 and the
chain jump landed at address 0, so the monitor displayed a fault
inside the chain dispatch instead of the client's. A QEMU run caught
it before hardware did; the cells now hold variable addresses, as the
monitor's own Int2fHook does.

## Frame and record

At chain time `EBP` points at the live `Client_Reg_Struc` — the same
structure the JemmEx display formats (verification Q2, proven). The
record's register block is that frame minus its reserved dword, plus
CR0/CR2/CR4 read live at hook time (they are not in the frame). CR2 and
CR4 are stored under their true names; the screen's "CR2" field prints
CR4 for non-0Eh exceptions, and the record deliberately does not
inherit that quirk.

V86 segment arithmetic applies throughout: `[CS:IP]` bytes are read
from `CS*16+EIP`, the 192-byte stack capture from `SS*16+ESP`, both
clamped at the 1 MiB boundary with the remainder padded with 0xA5 and
flagged in the record (V86 addresses wrap there; the capture records
what the V86 machine could actually address).

Record layout (512 B, little-endian) is defined once, in
`crates/crashlog/tools/crashlog_parse.py`, and mirrored by the JLM, the
reader and the tests. The reserved region (offset 0x150, 172 bytes)
carries the Ferric core instrumentation fields — ESP watermark, DMA
physical/linear pair, tail-canary state — at its head. In this version
nothing populates them; they are written as zeros, the reader and
parser label them "reserved, not populated", and their arrival later
must not change the format version: consumers that ignore the reserved
region parse a v1 record unchanged.

## Disk path

- `C:\CRASHLOG.BIN`, 64 records × 512 B, no header sector. Order is
  reconstructed from sequence numbers, so a torn write costs at most
  one record.
- All filesystem work happens in DOS, in the setup utility
  (`CRASHSET.COM`), never in the JLM and never at fault time: it
  creates/zeroes the file, walks the FAT itself (INT 25h reads against
  the drive's BPB, partition base from the BPB hidden-sectors field),
  expands the cluster chain to one absolute LBA per record slot,
  captures the CHS geometry (INT 13h AH=08h), probes EDD
  (AH=41h/BX=55AAh), scans the existing ring for the highest sequence
  number, and hands the finished table to the JLM in one CONFIG call
  through the JLM's V86 API (INT 2Fh AX=1684h, device 0xFD07). The
  link exports the DDB at ordinal 1 (`export _ddb.1`, as gate1-svc
  and ferric-pmu both do): JLOAD's SetDDB registers the module's
  first export as the DDB for the 1684h scan, and without the export
  the module loads and DllMain runs but no client can find the
  device — the second defect the first QEMU run caught.
- The JLM validates the table (magic, 64 slots, no zero LBA) and arms.
  A fragmented file is fine — the table is per-slot — as long as it has
  exactly 64 sectors. A file whose slots fall outside CHS reach refuses
  to arm in CHS mode, exactly as the verification report prescribes;
  EDD mode has no such limit.
- At fault time the JLM assembles the record in JLOAD's 4 kB DOS
  buffer (linear address captured at load via the `GetDOSBuffer`
  service, which is only valid during the init phase — one more reason
  nothing about the disk is discovered late), then performs **one**
  BIOS write of one sector to the next slot: AH=43h with a prebuilt
  disk-address packet if EDD was armed, AH=03h with the precomputed CHS
  triple otherwise. One retry, then it gives up and chains. The write
  runs through Jemm's nested execution (`Begin_Nest_Exec` /
  `Exec_Int` / `End_Nest_Exec`) with the faulting client's frame saved
  first and restored after, so the frame the display later prints is
  byte-identical to the one the recorder read.
- Sequence state: the JLM keeps `next_seq` in its own memory, seeded
  by the setup utility's ring scan at CONFIG time; the slot is
  `next_seq mod 64`. The counter only advances after a successful
  write, so a failed write is retried into the same slot by the next
  fault rather than leaving a phantom gap.

## Arm / disarm / tag

- Verbs on the V86 API: 0 = ping/version, 1 = CONFIG (arm), 2 = DISARM,
  3 = STATUS, 4 = SETTAG. The context tag is a 16-byte cell in the JLM;
  `CLTAG.COM` stamps it from a test BAT (e.g. a run ID) so records
  self-label. The tag is also carried in the CONFIG block so a fresh
  arm can preset it.
- Disarmed or unconfigured, the hooks still chain and do nothing else:
  stock behaviour exactly. Renaming the buffer file mid-session cannot
  be detected without fault-time filesystem access, which the design
  forbids; the observable behaviour in that case stays stock (display
  proceeds, no hang) and the write goes to the already-resolved
  sectors. Disarm through the verb, not the filesystem.

## Why pure assembly, and the guardrail exception

The JLM is a single NASM unit (plus the usual DDB stub shape), not a
Rust core behind a stub like the larger JLMs: everything it does —
frame copies, a bitwise CRC-16, CMOS port reads, one nested-exec BIOS
call — is assembly-shaped, and the fault path stays auditable in one
file. The DOS utilities follow the cbprobe pure-`.COM` pattern; the
reader is a hand-headed MZ `.EXE` that reads the ring one record at a
time into its own segment — an early build allocated a 32 KiB buffer
for the whole ring, and DOS refused the allocation in the loaded
profile the reader must run beside, so the reader never started
there. A test utility has to fit next to the drivers it inspects.

Three more defects the QEMU runs caught, recorded because each is a
trap the next author would walk into again:

- The EDD disk address packet's LBA must be stored before AX is
  loaded with DS for the packet's segment field — AX is EAX's low
  half, so the other order arms the recorder against a nonsense LBA
  and every ring scan concludes the ring is empty (the recorder then
  restarts its sequence at 0 and overwrites history).
- The utilities' hex printers hold their value in BX/BL across
  prints: INT 21h AH=02h returns the printed character in AL and
  leaves AH=02h, so a printer that re-reads AX after its first byte
  prints the hex of the ASCII it just emitted.
- The chain fixture stamps the inter-application area at linear
  0x4F0 (segment 0040h, offset 00F0h) — 0x400F0 is a different,
  unrelated address, and the fault still gets handled either way, so
  only the checker's zero stamp betrays the mistake.

`scripts/check_readonly.py` mechanically forbids INT 13h write
functions (AH=03h/43h) in target sources — a Gates 0–2 guardrail for
the read-only storage programme. CRASHLOG is write-by-design under its
own spec and the 2026-11-30 ruling, so its `build.sh` does not run that
scan over the recorder sources; it runs the 386 asm-purity check on
every new source and the `--forbid-int21` scan over the JLM (the JLM
contains no INT 21h by construction — DOS is the setup utility's job).
The exception is deliberate and confined to this crate.

## Test plan (re-scoped to the V86 basis)

Per the amended spec §5:

1. **QEMU, V86 class.** A deliberate V86 fault generator (`FLTGEN.COM`:
   magic register state, known stack, UD2) faults under the armed
   recorder. The record must land in the image's `CRASHLOG.BIN`, CRC
   valid, and the host parser must agree with the generator's known
   state field-for-field (registers, [CS:IP] bytes, stack head,
   exception number). The reader, run in the same boot, must print the
   same fields.
2. **QEMU, chain proof.** A test-only JLM (`CLTEST.JLM`) hooked into
   the same fault chain *before* the recorder must still receive the
   fault after the recorder chains; it marks a cell in the
   inter-application communication area, and a DOS checker confirms
   the mark. This is the regression test for the chain discipline.
3. **QEMU, negative coverage (the gap, tested as a gap).** A
   DPMI-client fault (`DPMFLT.COM` under HDPMI32i) under the armed
   recorder must produce **no** record and proceed exactly as stock.
4. **QEMU, negative storage.** Recorder armed, buffer file deleted
   mid-session: the next V86 fault displays exactly as stock and the
   machine does not hang.
5. **Silicon (later legs, not this build).** The EDD probe
   (`CLDPROBE.COM`, ~20 lines around AH=41h/AH=48h) settles INT 13h
   extensions on the DynaBook BIOS before the recorder's disk path is
   trusted there; then a V86 fault generator end-to-end on the real
   BIOS/disk path, then an armed soak during freeze-test rungs.

## Gate build and pinned artifacts (2026-12-01)

The crate was built in the pinned Docker gate image
(`ferric-dos-build:gate1`, image `3cf83690f002`) from a bundle of
`feat/crashlog` at `0516a54` (bundle sha256
`db9bb2519a052a39953d05b521c54c5b76cb7c1909dda11447be36574e500b30`),
cloned fresh on the gate machine. Build exit 0; guardrails in the
build: asm purity clean (9 source files), read-only guardrail clean
in `--forbid-int21` mode over the JLM. Receipts:
`out/crashlog-gate-output.log`, `out/crashlog-gate-result.txt`
(`exit=0 at 2026-12-01T00:58:06-04:00`).

Pinned artifacts (gate build is canonical; sizes and sha256):

| Artifact | Bytes | SHA-256 | vs local build |
|---|---|---|---|
| CRASHLOG.JLM | 7,168 | `3b236e8a58ef39046772a4d8c5c8bb69947f265d04858115104273420f741f9b` | differs (see below) |
| CLDPROBE.COM | 429 | `37a9bf4af77b3e65a8fc11c8849b3d71074aa4f4be593f8932f0b1ba36c4cad5` | identical |
| CRASHSET.COM | 14,076 | `4ded2ac60b91f8269e88eaee2abdc268b9e498d28cc96d08ca8e35eb251e1297` | identical |
| CLTAG.COM | 194 | `42248d863b634ede88adacb721147e77e1ffef0d8efe5c7ba0e7aaa7c133e4fd` | identical |
| CRASHLOG.EXE | 2,470 | `6a267628816ce396619266ab3d5118f6bc0264f1f4dd5215bdd86f26ea93b7f8` | identical |
| FLTGEN.COM | 364 | `e75d0adcdf22c48323e613b3b8107af9b5d1271605d139a94d35937733c39916` | identical |
| DPMFLT.COM | 163 | `00717722a72b265394904304c986353ad5f380c96e3e5fddad60f28b970295c5` | identical |

The gate-built CRASHLOG.JLM differs from the local build
(`41f68901bcda66414a0ba5aac44c625ac2fb81227cb28abb7f814d8cadd1b8e4`)
in exactly 2 of 7,168 bytes, at file offsets 0x80–0x81 in the header
region; code and data are byte-identical. Because the recorder JLM is
not byte-identical to the local build, the QEMU smoke (hardwired to
the local build outputs) was not re-run against the gate artifacts:
the 30/30 result stands for the local byte set, and the six utility
artifacts the smoke also exercises are byte-identical between the
two builds. The gate-built JLM's first silicon exercise is the
CLDPROBE-first leg sequence in the test plan above.

## Silicon leg 1 (2026-12-01): CRASHSET's DOS reads fail; re-based on INT 13h

The leg ran the test plan's step 5 sequence on the DynaBook
(`C:\CL\RUNCL.BAT`: CLDPROBE, JLOAD, CRASHSET, CLTAG, FLTGEN,
reader). CLDPROBE had already answered EDD 2.1 present. The
recorder JLM loaded, FLTGEN produced exactly its designed fault
(exception 06 at the UD2, magic register state, JemmEx stock
display), but **CRASHSET failed at stage 1** — its first
`read_logical` — so the ring file was never created and nothing
was recorded (reader: `C:\CRASHLOG.BIN not found`).

Root cause, isolated on silicon by the new `CL25PROBE.COM`
(crate asm, added to the build's utility set): CRASHSET's setup
walk read the volume through the **INT 25h packet form**. On the
machine's DOS 7.10 that call fails (`AX=0207h`); the DOS 7
absolute-read alternative, INT 21h AX=7305h, also fails
(`AX=0057h`). The classic INT 25h form works but addresses only
logical sectors 0–65535, useless across a ~20 GB volume. INT 13h
EDD reads work (CLDPROBE, and CL25PROBE's own AH=42h read).

Fix: `read_logical` no longer uses any DOS disk service.
`discover_volume` runs once at arm time (new stage 0): LBA 0 is
tried as a superfloppy VBR (BPB-plausible, hidden sectors 0 —
the QEMU harness form); otherwise the MBR entries are scanned
and a candidate's VBR must be BPB-plausible **and** state its
own base in the hidden-sectors field, equal to the entry's LBA
start, before it is trusted as C:'s base. Every logical read
then goes through the existing `read_bios_sector` (INT 13h EDD,
CHS fallback) at base + sector — the same BIOS path the
recorder itself uses at fault time. The discovered base is
printed in the arm log (`CRASHSET: volume base LBA <n>`).

The QEMU smoke re-passes 30/30 with the fixed CRASHSET (the
harness image exercises the superfloppy path). A gate rebuild
and the silicon re-run of the leg follow; the recorder JLM is
unchanged by this fix.

## Silicon leg 1b (2026-12-01): the stage-4 scan bug

The re-based CRASHSET got further on silicon: discovery found
the volume (base LBA 63), the BPB walk passed, and the ring
file was created -- then the stage-4 re-scan (find_ring_file
again, to locate the file it had just created) reported a disk
I/O error. The volume is FAT32 (spc 32, root at cluster 2), a
path the QEMU smoke never exercises (its image is FAT16), and
stage 4's message also fires on a plain not-found, so the
message itself could not be trusted.

A probe series (CLWALK/CLWALK2: independent re-implementations
of the discovery, geometry, and root-chain walk) cleared the
disk entirely: the BPB geometry matched CRASHSET's own
derivation, the root sector read fine, a 64K-straddling buffer
read fine, and the walk found CRASHLOG.BIN in cluster 2
(first_cluster 48105, size 32768). A splice repro (CLREPRO:
CRASHSET's own front half and routines verbatim behind a
delete/find/create/find driver) then reproduced the failure in
isolation: FIND2 returned absent with dir_end set. A per-sector
manual scan using CRASHSET's read_logical + scan_dir_sector
hit the file at sector 6 of the cluster, and an instrumented
scan_cluster_dir traced the sectors it actually visited:
19094, then 19028 -- not 19095.

Root cause: scan_cluster_dir keeps the sector number in EAX
across `call scan_dir_sector`, and scan_dir_sector clobbers
AL/AX (name compares, entry fields) and CX (its entry
counter). After sector 0 the pointer was garbage
(19094 = 0x4A96; AL left as 0x53 by the scan, `inc eax` yielded
0x4A54 = 19028), the walk read a data-area sector, saw a zero
"entry", concluded end-of-directory, and reported the file
absent. find_ring_file's FAT16 loop held the same pattern
(sector in EAX, count in ECX, neither preserved across the
scan). QEMU hid it because the smoke's empty root always put
the file in sector 0, where the scan matches before the
corruption matters.

Fix: both loops now preserve EAX and ECX across
scan_dir_sector (the pops do not affect flags, so the scan's
CF survives). The QEMU smoke now writes 40 filler root entries
into its image, pushing the created ring file into root
sector 2: the pre-fix CRASHSET fails that smoke at "recorder
armed" and the fixed one passes 30/30.

Separately, the probes showed volume discovery failing
transiently on roughly half the runs and succeeding on an
immediate retry. read_bios_sector's EDD path now makes up to
three attempts with a drive reset between them, so one
transient failure cannot fail the arm.

## Silicon leg 2: arm fixed, record missing inside the fault path

The stage-4 fix (gate `f6c99d1`, CRASHSET `e79db5cb…`) ran on
2026-12-01: CRASHSET printed `volume base LBA 63` and
`recorder armed, mode=EDD` — every arm stage now passes on the
FAT32 volume. The ring file's slot LBAs were independently verified
on the machine (spliced probe running find + expand verbatim:
first_cluster 48105, 64 LBAs, LBA0 = 1558453 = the hand-computed
absolute sector). The fault fired as designed. No record landed.

Interrogating the still-resident recorder through its status verb
afterwards: `HOOKED=FFFFFFFF`, `CURFAULT=06` (the fault-6 hook
stub ran and entered the record path), `WRITTEN=0`, `FAILED=0`,
`BIOS_AH=00`. The write was neither completed nor counted as
failed — execution left the record path without booking an
outcome. A divide-by-zero discriminator was inconclusive: #DE is
reflected to the DOS handler and never reaches the unhandled-fault
chain, so it cannot exercise a hook.

Ruled out by direct comparison: the DynaBook's JEMMEX.EXE is
byte-identical to the QEMU smoke image's (`b9b9f7a5…`), loaded
with the same `NOEMS D=64` switches, and the smoke's connected
profile (resident HDPMI32i + Ferric core) records correctly. The
remaining deltas are the real BIOS INT 13h path, real hardware
state at fault time, and the nested-exec BIOS call the write
depends on.

The recorder now carries fault-path milestones (`last_stage`,
plus the busy flag) in the status block's previously reserved
bytes 6–7: 1 entered, 2 header+RTC, 3 copies+tag, 4 assembled,
5 write entered, 6 nested exec entered, 7 nested exec returned,
8 frame restored, 9 write returned, 10 outcome booked. One
silicon fault against the instrumented build names the death
point exactly. QEMU smoke remains 30/30 with the markers in.

## Silicon leg 3: the milestone readout

The instrumented build (gate `d0e0bf8`, JLM `6d0ae860…`; the
gate binary itself re-verified 30/30 in the QEMU smoke after a
sandbox-local link proved stale) ran on 2026-12-01. Status
afterwards: `CURFAULT=06 STAGE=01 BUSY=01 WRITTEN=0 FAILED=0`,
tag correctly `SILICON-1`. record_fault is entered, stores its
first milestone, and never returns — the busy flag is still set.
The death window is the first block: the 512-byte zero + header
stores at dosbuf_linear (the monitor's GetDOSBuffer address),
the first frame read ([EBP+36] Client_Error), and the RTC loop.
The JLM's own data segment is provably writable at fault time
(the milestone and cur_fault stores land), so suspicion centres
on the DOS buffer address and the frame pointer. Milestones
11/12 split the window and the status block now reports
dosbuf_linear for the next leg.

## Silicon leg 4: convicted — the first string op

The window-split build (gate `a1ede2e`, JLM `3bbba0f5…`, QEMU
30/30 as the gate binary) read back `STAGE=01 BUSY=01
DOSBUF=0000E3E0`. record_fault dies at its first string op:
the `rep stosd` zeroing the record at the DOS buffer. All
DS-addressed accesses at fault time work (the milestone and
cur_fault stores land; dosbuf_linear itself reads back
correctly). The string ops write through ES, whose entry state
the chain does not guarantee — on this machine the hook is
reached via the monitor's interactive exception display,
unlike the QEMU roll-on path. Fix: record_fault saves ES and
sets ES := DS on entry, restoring it at the single exit.

## Silicon leg 5: RECORDED — CRASHLOG is silicon-proven

The ES-normalised build (gate `dde4089`, JLM `73755fd7…`,
CRASHSET unchanged `e79db5cb…`; QEMU smoke 30/30 against the
gate binary) ran on 2026-12-01. Status afterwards:
`NEXT=1 WRITTEN=1 FAILED=0 STAGE=0A BUSY=00` — record_fault
ran to completion and booked the write. The collected ring
(`2dd0c480…`) parses to exactly one valid record, matching
FLTGEN's known state field-for-field: exception 06,
EAX=11223344 EBX=55667788 ECX=99AABBCC EDX=DDEEFF00
ESI=0FF0E0D0 EDI=0C0B0A09 EBP=12345678, CS:EIP=0C03:00000189
and SS:ESP=0C03:0000022C (the console log's own values),
[CS:IP] bytes 0F 0B (the UD2) followed by FLTGEN's code, the
planted stack marker "STKMARK!" at the head of the stack
capture, tag SILICON-1, RTC 2026-12-01 18:15:02. The DOS
reader (CRASHLOG.EXE) dumps the same record newest-first.

The full chain is now proven on the real machine: CRASHSET
arms on the FAT32 volume using BIOS reads only, the recorder
hooks the V86 unhandled-fault chain, assembles the record,
and lands one raw INT 13h EDD sector write at fault time.

The milestones stay: they are what made the silicon failure
diagnosable, and a crash recorder whose own failure mode is
silence needs them permanently.

Known cosmetic defect, not gating: the DOS reader prints the
record's RTC year as "2612" (its century-byte formatting);
the host parser renders the same bytes correctly as 2026.
