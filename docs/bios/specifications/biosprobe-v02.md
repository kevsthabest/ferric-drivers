# BIOSPROBE v0.2 - draft capture contract

Status: design in progress, not an approval to run a probe. This document separates the requested read-only collection from platform operations whose safety and restoration still need review. The goal is to produce reproducible evidence about the BIOS-visible high-memory range, and to identify what remains necessary for an independent physical-chip backup. A successful capture, two identical captures, or an emulator run cannot establish physical flash identity or recovery capability.

## Scope and access classes

- No flash identification commands, writes to flash addresses, erase/program functions, chipset configuration changes, CMOS/RTC accesses, EC/KBC access, or hardware probing dispatch through AgentD. There is no override to bypass compatibility or safety checks.
- Memory collection uses a BIOS-mediated read method only after its exact inputs, error semantics and implementation have been established. INT 15h AH=87h is a candidate because v0.1 uses it; BIOS internals, A20 and interrupt-state effects are not established. A BIOS call is not automatically passive or safe. If the method cannot satisfy the review, stop without capturing.
- Chipset identification is a separate preflight step. A PCI BIOS configuration-read service or mechanism-1 access must be reviewed for its actual effects. Mechanism 1 writes the CF8 address latch even for a configuration read; if used, the exact prior latch and interrupt state must be restored on all exits. Check the expected host and southbridge IDs and their functions; do not accept a merely similar laptop. IDs and a prior capture are compatibility evidence, not proof of ROM decoding, flash identity or safety.
- Do not scan all PCI configuration bytes as a prerequisite. Read only documented fields necessary for compatibility; avoid status or device registers whose read behavior is unknown. Any path that cannot identify the platform unambiguously fails closed before memory collection. Resolve DOS/V86, privilege and BIOS-service assumptions before implementation.

## Capture and output

- Target standalone DOS executable for the Pentium III, without an external DOS extender. Build from reviewable source using a pinned, documented toolchain. CPU and execution-environment checks must precede use of instructions or interfaces that require them.
- Require an explicit capture mode. A high-memory capture consists of exactly 0x80000 bytes from BIOS-visible 0xfff80000 through 0xffffffff, read in bounded chunks. Arithmetic must reject wraparound except for the defined inclusive endpoint; descriptors, buffer boundaries and DOS memory allocation must be reviewed. Never fall back to commands or register changes if a read fails.
- Create new outputs exclusively. Never overwrite an existing capture. On a read, short write, close, allocation or compatibility error, return nonzero and record operation, address, requested/completed length and available DOS/BIOS error codes. Preserve partial data as explicitly incomplete; never report it as a successful capture. Do not delete existing user files.
- Record a per-run manifest with program version and build hash, access method, preflight results, requested ranges, actual byte counts, error codes, completion status and a checksum/hash for each successful output. Do not include unnecessary machine identifiers. File names and format must be DOS-compatible, and any manifest remains private by default. Host-side SHA-256 is acceptable when the DOS program cannot reasonably implement it; the target-side integrity method must be specified before implementation.
- Capture twice into distinct files only as a proposed methodology, after the safety gate. Distinct names alone do not prove independent reads; the runtime must perform each read separately and record its result. Host verification must confirm both lengths and hashes and compare bytes. Agreement demonstrates repeatability of the BIOS-visible view, not direct flash contents. Independent physical reading and recovery qualification remain separate milestones.

## Restoration and failure requirements

Track every temporary state actually changed by the implementation, including interrupt and segment state, PCI address latch if applicable, handles and allocated memory. Define restoration and error handling for success and all failure paths; do not claim an exact restoration guarantee until it is tested and reviewed. Avoid entering modes or using interfaces with unresolved effects. Output I/O is allowed as required for capture, but no firmware or device-configuration writes are permitted.

## Verification and approval gates

1. Review source and platform-specific documentation; explicitly classify each BIOS call, port operation and state transition. Resolve the capture method, compatibility check, DOS build toolchain and error-reporting design before implementation is considered complete.
2. Test build reproducibility, preflight rejection, argument handling, existing-file rejection, short reads/writes, close failures, incomplete captures, exact sizes, checksum values and cleanup. Exercise relevant behavior in an emulator with stubbed devices and observable forbidden operations; a successful emulator test does not establish hardware safety.
3. Obtain independent source and static review, including inspection of the final DOS executable against source and a check that forbidden operations are absent. Record exact binary hash and test results.
4. Before any Dynabook execution, obtain explicit human approval for that exact binary, operations, preflight and capture procedure. No approval is inferred from this design document.
5. After an approved run, compare two independently collected files offline and document limitations. Only an independently qualified physical reader and recovery path can resolve physical-chip identity.

## Existing evidence

`tools/biosprobe/biosprobe.S` uses INT 15h/87h for its high range, and its PCI scan writes and restores CF8. Its log reports existing-file/create failures for several artifacts, so those artifacts are not automatically from the high-capture run. See `docs/findings/initial-evidence.md` and `docs/findings/updater-stub.md`. The v0.1 code is reference material, not a verified basis for executing v0.2.


## Resolved v0.2 design specification (offline implementation baseline)

Status: design specified for offline implementation, static review, and
emulator testing; **NOT approved for physical hardware execution**.

1. **Toolchain:** NASM 2.16.01 in pinned Docker image `ferric-dos-build:gate0`
   (`sha256:ed5e71c4d1781f23fb07020d0d86da9d2b48344147c43f832467d759711c5dc5`),
   producing a standalone 16-bit DOS `.COM` executable.
2. **Preflight (fail-closed before any high-memory read):**
   - **CPU & mode:** verify `EFLAGS.ID` / `CPUID` support and check `SMSW` bit 0
     (`PE == 0`, real mode). Reject V86/protected mode (`PE == 1`) with a
     nonzero exit code.
   - **PCI BIOS (`INT 1Ah`):** call `AX=B101h` (PCI BIOS installation check),
     then `AX=B10Ah` (read config dword) for `00:00.0` (`10b9:1644`),
     `00:07.0` (`10b9:1533`), and `00:08.0` (`10b9:7101`). Using `INT 1Ah`
     avoids direct `CF8`/`CFC` port writes by BIOSPROBE itself. Fail closed on
     any missing service or ID mismatch.
3. **Capture & integrity:**
   - Read 32 chunks of `0x4000` bytes (`0x80000` total) from `0xfff80000`
     through `0xffffffff` via `INT 15h AH=87h` into a `0x4000`-byte COM-owned
     buffer, checking `CF == 0` and `AH == 0` on every chunk.
   - Compute target-side IEEE 802.3 CRC-32 across all written bytes; host-side
     verification uses `tools/firmware-analyzer/verify_capture_pair.py` for
     exact length (`0x80000`), SHA-256, and byte-for-byte comparison.
4. **Output & manifest:**
   - Require explicit output filename; create exclusively via `INT 21h AH=5Bh`
     (fail if file exists).
   - Write a private DOS-compatible manifest (`.TXT`) recording version,
     preflight IDs, chunk count, total bytes, CRC-32, and any DOS/BIOS error
     code + failing address/operation on abort.
