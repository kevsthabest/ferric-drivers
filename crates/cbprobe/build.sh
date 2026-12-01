#!/bin/sh
set -eu

# Build the Gate 4b CBPROBE.COM utility inside ferric-dos-build:gate1.
# Pure 16-bit NASM: PCI configuration reads work from real mode with
# 32-bit port I/O, so like APMSTAT there is no 32-bit core to link -
# one flat COM is the tool.
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
cd "${ROOT_DIR}"

OUT_DIR="${ROOT_DIR}/out"
mkdir -p "${OUT_DIR}"

echo "[cbprobe] Checking VBE client assembly purity..."
python3 scripts/check_asm_purity.py crates/cbprobe/asm/vbectl.asm crates/cbprobe/asm/vbeprobe.asm crates/cbprobe/asm/vbediag.asm crates/cbprobe/asm/vbeuptst.asm crates/cbprobe/asm/vbescrl.asm crates/cbprobe/asm/vbescrl2.asm crates/cbprobe/asm/vbecurp.asm crates/cbprobe/asm/vbecurp2.asm crates/cbprobe/asm/vbesurf.asm crates/cbprobe/asm/vbecurq.asm crates/cbprobe/asm/vbecurq2.asm crates/cbprobe/asm/vbecorq.asm crates/cbprobe/asm/vbestart.asm crates/cbprobe/asm/vbescan.asm crates/cbprobe/asm/vbepal.asm crates/cbprobe/asm/vbepm.asm crates/cbprobe/asm/vbeaccq.asm

echo "[cbprobe] Assembling CBPROBE.COM, CBINIT.COM, WPROBE.COM, WSCAN.COM, WCONN.COM, USBPROBE.COM, USBCP.COM, EXFAT.COM, NTFS.COM, FSLOAD.COM, XREDIR.COM, USBEJECT.COM, USBDRV.SYS, AUDPROBE.COM, MIXER.COM, PWRCTL.COM, VBEPROBE.COM, VBECTL.COM, and EHCPROBE.COM..."
nasm -f bin -o "${OUT_DIR}/CBPROBE.COM" crates/cbprobe/asm/cbprobe.asm
nasm -f bin -o "${OUT_DIR}/CBINIT.COM" crates/cbprobe/asm/cbinit.asm
nasm -f bin -o "${OUT_DIR}/WPROBE.COM" crates/cbprobe/asm/wprobe.asm
nasm -f bin -o "${OUT_DIR}/WSCAN.COM" crates/cbprobe/asm/wscan.asm
nasm -f bin -o "${OUT_DIR}/WCONN.COM" crates/cbprobe/asm/wconn.asm
nasm -f bin -o "${OUT_DIR}/USBPROBE.COM" crates/cbprobe/asm/usbprobe.asm
nasm -f bin -o "${OUT_DIR}/USBCP.COM" crates/cbprobe/asm/usbcp.asm
nasm -f bin -o "${OUT_DIR}/EXFAT.COM" crates/cbprobe/asm/exfat.asm
nasm -f bin -o "${OUT_DIR}/NTFS.COM" crates/cbprobe/asm/ntfs.asm
nasm -f bin -o "${OUT_DIR}/FSLOAD.COM" crates/cbprobe/asm/fsload.asm
nasm -f bin -o "${OUT_DIR}/XREDIR.COM" crates/cbprobe/asm/xredir.asm
nasm -f bin -o "${OUT_DIR}/USBEJECT.COM" crates/cbprobe/asm/usbeject.asm
nasm -f bin -o "${OUT_DIR}/USBDRV.SYS" crates/cbprobe/asm/usbdrv.asm
nasm -f bin -o "${OUT_DIR}/AUDPROBE.COM" crates/cbprobe/asm/audprobe.asm
nasm -f bin -o "${OUT_DIR}/MIXER.COM" crates/cbprobe/asm/mixer.asm
nasm -f bin -o "${OUT_DIR}/PWRCTL.COM" crates/cbprobe/asm/pwrctl.asm
nasm -f bin -o "${OUT_DIR}/VBEPROBE.COM" crates/cbprobe/asm/vbeprobe.asm
nasm -f bin -o "${OUT_DIR}/VBECTL.COM" crates/cbprobe/asm/vbectl.asm
nasm -f bin -o "${OUT_DIR}/EHCPROBE.COM" crates/cbprobe/asm/ehcprobe.asm
nasm -f bin -o "${OUT_DIR}/SDPROBE.COM" crates/cbprobe/asm/sdprobe.asm
nasm -f bin -o "${OUT_DIR}/SF2LOAD.COM" crates/cbprobe/asm/sf2load.asm

COM_SIZE="$(wc -c < "${OUT_DIR}/CBPROBE.COM")"
INIT_SIZE="$(wc -c < "${OUT_DIR}/CBINIT.COM")"
WP_SIZE="$(wc -c < "${OUT_DIR}/WPROBE.COM")"
WS_SIZE="$(wc -c < "${OUT_DIR}/WSCAN.COM")"
WC_SIZE="$(wc -c < "${OUT_DIR}/WCONN.COM")"
UP_SIZE="$(wc -c < "${OUT_DIR}/USBPROBE.COM")"
UC_SIZE="$(wc -c < "${OUT_DIR}/USBCP.COM")"
XF_SIZE="$(wc -c < "${OUT_DIR}/EXFAT.COM")"
NT_SIZE="$(wc -c < "${OUT_DIR}/NTFS.COM")"
FL_SIZE="$(wc -c < "${OUT_DIR}/FSLOAD.COM")"
XR_SIZE="$(wc -c < "${OUT_DIR}/XREDIR.COM")"
UE_SIZE="$(wc -c < "${OUT_DIR}/USBEJECT.COM")"
UD_SIZE="$(wc -c < "${OUT_DIR}/USBDRV.SYS")"
AP_SIZE="$(wc -c < "${OUT_DIR}/AUDPROBE.COM")"
MX_SIZE="$(wc -c < "${OUT_DIR}/MIXER.COM")"
PC_SIZE="$(wc -c < "${OUT_DIR}/PWRCTL.COM")"
VP_SIZE="$(wc -c < "${OUT_DIR}/VBEPROBE.COM")"
VC_SIZE="$(wc -c < "${OUT_DIR}/VBECTL.COM")"
EH_SIZE="$(wc -c < "${OUT_DIR}/EHCPROBE.COM")"
SD_SIZE="$(wc -c < "${OUT_DIR}/SDPROBE.COM")"
SF_SIZE="$(wc -c < "${OUT_DIR}/SF2LOAD.COM")"
echo "[cbprobe] Built CBPROBE.COM (${COM_SIZE} B), CBINIT.COM (${INIT_SIZE} B), WPROBE.COM (${WP_SIZE} B), WSCAN.COM (${WS_SIZE} B), WCONN.COM (${WC_SIZE} B), USBPROBE.COM (${UP_SIZE} B), USBCP.COM (${UC_SIZE} B), EXFAT.COM (${XF_SIZE} B), NTFS.COM (${NT_SIZE} B), FSLOAD.COM (${FL_SIZE} B), XREDIR.COM (${XR_SIZE} B), USBEJECT.COM (${UE_SIZE} B), USBDRV.SYS (${UD_SIZE} B), AUDPROBE.COM (${AP_SIZE} B), MIXER.COM (${MX_SIZE} B), PWRCTL.COM (${PC_SIZE} B), VBEPROBE.COM (${VP_SIZE} B), VBECTL.COM (${VC_SIZE} B), EHCPROBE.COM (${EH_SIZE} B), SDPROBE.COM (${SD_SIZE} B), SF2LOAD.COM (${SF_SIZE} B)"
sha256sum "${OUT_DIR}/CBPROBE.COM" "${OUT_DIR}/CBINIT.COM" "${OUT_DIR}/WPROBE.COM" "${OUT_DIR}/WSCAN.COM" "${OUT_DIR}/WCONN.COM" "${OUT_DIR}/USBPROBE.COM" "${OUT_DIR}/USBCP.COM" "${OUT_DIR}/EXFAT.COM" "${OUT_DIR}/NTFS.COM" "${OUT_DIR}/FSLOAD.COM" "${OUT_DIR}/XREDIR.COM" "${OUT_DIR}/USBEJECT.COM" "${OUT_DIR}/USBDRV.SYS" "${OUT_DIR}/AUDPROBE.COM" "${OUT_DIR}/MIXER.COM" "${OUT_DIR}/PWRCTL.COM" "${OUT_DIR}/VBEPROBE.COM" "${OUT_DIR}/VBECTL.COM" "${OUT_DIR}/EHCPROBE.COM" "${OUT_DIR}/SDPROBE.COM" "${OUT_DIR}/SF2LOAD.COM"

# Memory integrity diagnostic (read-only scan).
nasm -f bin -o "${OUT_DIR}/MCBCHECK.COM" crates/cbprobe/asm/mcbcheck.asm
sha256sum "${OUT_DIR}/MCBCHECK.COM"

nasm -f bin -o "${OUT_DIR}/VBEDIAG.COM" crates/cbprobe/asm/vbediag.asm
sha256sum "${OUT_DIR}/VBEDIAG.COM"

# Negotiated-upload (op 7) test client; backend-agnostic unlike VBEBENCH /G.
nasm -f bin -o "${OUT_DIR}/VBEUPTST.COM" crates/cbprobe/asm/vbeuptst.asm
sha256sum "${OUT_DIR}/VBEUPTST.COM"

# Screen-to-screen BitBlt pixel proof at scroll geometry; backend-agnostic.
nasm -f bin -o "${OUT_DIR}/VBESCRL.COM" crates/cbprobe/asm/vbescrl.asm
sha256sum "${OUT_DIR}/VBESCRL.COM"

# Second-generation scroll diagnostic: three sections (16bpp, 16bpp after
# one FillRect, 32bpp) discriminating the downward-BitBlt silicon failure.
nasm -f bin -o "${OUT_DIR}/VBESCRL2.COM" crates/cbprobe/asm/vbescrl2.asm
sha256sum "${OUT_DIR}/VBESCRL2.COM"

# Phase 3 hardware-cursor qualification probes: standalone PCI/MMIO
# diagnostic, no VBE.JLM provider involved.
nasm -f bin -o "${OUT_DIR}/VBECURP.COM" crates/cbprobe/asm/vbecurp.asm
sha256sum "${OUT_DIR}/VBECURP.COM"

# v2 of the cursor probes: v1's sections plus the CRTC 0x38-0x3A
# data-readback section and the report-only 0x39 RMW simulation.
nasm -f bin -o "${OUT_DIR}/VBECURP2.COM" crates/cbprobe/asm/vbecurp2.asm
sha256sum "${OUT_DIR}/VBECURP2.COM"

# Phase 2 surface-ops (8-12) dispatched-path proof; backend-agnostic.
nasm -f bin -o "${OUT_DIR}/VBESURF.COM" crates/cbprobe/asm/vbesurf.asm
sha256sum "${OUT_DIR}/VBESURF.COM"

# Phase 3 cursor-ops (0x0D-0x13) dispatched-path audit; the full
# sequence needs the Trident cap bit, so under QEMU it proves the
# designed fail-closed refusal instead.
nasm -f bin -o "${OUT_DIR}/VBECURQ.COM" crates/cbprobe/asm/vbecurq.asm
sha256sum "${OUT_DIR}/VBECURQ.COM"

# VBECURQ variant walking a ConfigureArena offset ladder (1-4 mode
# pages, then the original top-derived region as control) to find
# where the driver-owned cursor reservation fits below the 4 MiB
# hardware limit; same cap-bit discipline and sequence as VBECURQ.
nasm -f bin -o "${OUT_DIR}/VBECURQ2.COM" crates/cbprobe/asm/vbecurq2.asm
sha256sum "${OUT_DIR}/VBECURQ2.COM"

# Phase 4 core-ops (0x14-0x1F) audit; on a pre-1.3 provider it takes
# the real-mode degrade path and pins the dispatcher's UNSUPPORTED
# refusal for the unallocated opcodes instead.
nasm -f bin -o "${OUT_DIR}/VBECORQ.COM" crates/cbprobe/asm/vbecorq.asm
sha256sum "${OUT_DIR}/VBECORQ.COM"

# Phase 4 silicon legs, one per capability family: display start
# (0x14/0x15, incl. the cursor-reservation obligation check),
# scanline length (0x16/0x17, incl. pitch adoption + page fit),
# palette/DAC (0x18-0x1B in an 8bpp mode), power (0x1E/0x1F,
# real-mode only, mask-driven).
nasm -f bin -o "${OUT_DIR}/VBESTART.COM" crates/cbprobe/asm/vbestart.asm
sha256sum "${OUT_DIR}/VBESTART.COM"
nasm -f bin -o "${OUT_DIR}/VBESCAN.COM" crates/cbprobe/asm/vbescan.asm
sha256sum "${OUT_DIR}/VBESCAN.COM"
nasm -f bin -o "${OUT_DIR}/VBEPAL.COM" crates/cbprobe/asm/vbepal.asm
sha256sum "${OUT_DIR}/VBEPAL.COM"
nasm -f bin -o "${OUT_DIR}/VBEPM.COM" crates/cbprobe/asm/vbepm.asm
sha256sum "${OUT_DIR}/VBEPM.COM"

# Phase 5 drawing-families leg (combined by design: the three
# families share one mode session and one readback discipline,
# and the log keeps a named field set per family): full ROP3 on
# fill/blit with pixel readback against an asm truth table, the
# pattern-operand probe, mono pattern fill opaque + transparent
# at an origin-anchoring offset, and DrawLine axis-aligned
# proofs plus the diagonal refusal.
nasm -f bin -o "${OUT_DIR}/VBEACCQ.COM" crates/cbprobe/asm/vbeaccq.asm
sha256sum "${OUT_DIR}/VBEACCQ.COM"

# Dedicated benchmark shares mode discovery and DPMI cleanup with VBECTL.
nasm -DVBE_BENCH=1 -f bin -o "${OUT_DIR}/VBEBENCH.COM" crates/cbprobe/asm/vbectl.asm
sha256sum "${OUT_DIR}/VBEBENCH.COM"
