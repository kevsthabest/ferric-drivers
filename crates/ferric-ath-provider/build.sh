#!/bin/sh
set -eu

# Build standalone Atheros resident JLM (out/ATH5K.JLM, DDB 0xFD0A).
ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
cd "${ROOT_DIR}"

OUT_DIR="${ROOT_DIR}/out"
mkdir -p "${OUT_DIR}"
cp crates/ferric-ath-provider/asm/wifigate.bat out/WIFIGATE.BAT
nasm -f bin -o out/athstub.bin crates/ferric-ath-provider/asm/athstub.asm
nasm -f bin -o out/MMIOCTRL.COM crates/ferric-ath-provider/asm/mmioctrl.asm
nasm -f bin -o out/MAPLOCAL.COM crates/ferric-ath-provider/asm/maplocal.asm
nasm -f bin -o out/ATHPROBE.COM crates/ferric-ath-provider/asm/athprobe.asm
nasm -f bin -o out/ATHDIAG.COM crates/ferric-ath-provider/asm/athdiag.asm
nasm -f bin -o out/ATHINIT.COM crates/ferric-ath-provider/asm/athinit.asm
nasm -f bin -o out/ATHSCAN.COM crates/ferric-ath-provider/asm/athscan.asm
if [ "${FERRIC_CONNECT_CHECKPOINTS:-0}" = 1 ]; then
    if [ "${FERRIC_AUTO_BEACON:-0}" = 1 ]; then
        start_detail=
        if [ "${FERRIC_FOREGROUND_AUTO_REVIEW:-0}" = 1 ]; then
            start_detail=-DSTART_DETAIL=1
        fi
        nasm -DCONNECT_RESULT=1 -DAUTO_BEACON=1 ${start_detail:+$start_detail} -f bin -o out/ATHCONN.COM crates/ferric-ath-provider/asm/athconn.asm
    else
        nasm -DCONNECT_RESULT=1 -f bin -o out/ATHCONN.COM crates/ferric-ath-provider/asm/athconn.asm
    fi
else
    nasm -f bin -o out/ATHCONN.COM crates/ferric-ath-provider/asm/athconn.asm
fi
nasm -f bin -o out/ATHMEM.COM crates/ferric-ath-provider/asm/athmem.asm
nasm -f bin -o out/ATHSTATE.COM crates/ferric-ath-provider/asm/athstate.asm
nasm -f bin -o out/ATHDISC.COM crates/ferric-ath-provider/asm/athdisc.asm
nasm -f bin -o out/ATHSTOP.COM crates/ferric-ath-provider/asm/athstop.asm
nasm -f bin -o out/PCIEVID.COM crates/ferric-ath-provider/asm/pcievid.asm
nasm -f bin -o out/PNPEVID.COM crates/ferric-ath-provider/asm/pnpevid.asm



echo "[ferric-ath-provider] 1/5 Building freestanding 32-bit Rust Atheros module (i386-unknown-none)..."
case "${FERRIC_RETAINED_BENCH:-0}:${FERRIC_PREP_ONLY:-0}:${FERRIC_CONNECT_CHECKPOINTS:-0}:${FERRIC_AUTO_BEACON:-0}" in
    0:0:0:0) set -- ;;
    1:0:0:0) set -- --features retained-bench ;;
    1:0:1:0) set -- --features connect-checkpoints ;;
    1:0:1:1) set -- --features auto-beacon ;;
    0:1:0:0) set -- --features prepare-only
         nasm -f bin -o out/ATHPREP.COM crates/ferric-ath-provider/asm/athprep.asm ;;
    *) echo "Invalid retained bench build mode" >&2; exit 2 ;;
esac
NET_DIAG_EXPORT=
case "${FERRIC_PACKET_TELEMETRY:-0}" in
    0) ;;
    1) test "${FERRIC_PACKET_BENCH:-0}:${FERRIC_CONNECT_CHECKPOINTS:-0}:${FERRIC_RETAINED_BENCH:-0}:${FERRIC_PREP_ONLY:-0}" = 1:1:1:0
       set -- "$@" --features packet-telemetry
       NET_DIAG_EXPORT=ath_dos_netdiag
       nasm -f bin -o out/ATHNET.COM crates/ferric-ath-provider/asm/athnet.asm
       python3 scripts/check_asm_purity.py crates/ferric-ath-provider/asm/athnet.asm ;;
    *) echo "Invalid packet telemetry mode" >&2; exit 2 ;;
esac
REJOIN_EXPORT=
case "${FERRIC_RECONNECT_BENCH:-0}" in
    0) ;;
    1) test "${FERRIC_AUTO_BEACON:-0}:${FERRIC_PACKET_BENCH:-0}:${FERRIC_PACKET_TELEMETRY:-0}" = 1:1:1
       set -- "$@" --features reconnect-bench
       REJOIN_EXPORT=ath_dos_rejoin
       nasm -DREJOIN_ONLY=1 -f bin -o out/ATHJOIN.COM crates/ferric-ath-provider/asm/athconn.asm ;;
    *) echo "Invalid reconnect mode" >&2; exit 2 ;;
esac
RECOVERY_EXPORT=
case "${FERRIC_FOREGROUND_RECOVERY_REVIEW:-0}" in
    0) ;;
    1) test "${FERRIC_RECONNECT_BENCH:-0}" = 1
       set -- "$@" --features foreground-recovery-review
       RECOVERY_EXPORT=ath_dos_recover
       RECOVERY_GENERATION_EXPORT=ath_dos_recovery_generation
       nasm -DRECOVERY_CLIENT=1 -f bin -o out/ATHRECOV.COM crates/ferric-ath-provider/asm/athconn.asm
       python3 scripts/check_asm_purity.py crates/ferric-ath-provider/asm/athrecov.inc ;;
    *) echo "Invalid foreground recovery review mode" >&2; exit 2 ;;
esac
RECOVERY_PROFILE_EXPORT=
case "${FERRIC_FOREGROUND_AUTO_REVIEW:-0}" in
    0) ;;
    1) test "${FERRIC_FOREGROUND_RECOVERY_REVIEW:-0}" = 1
       set -- "$@" --features foreground-auto-review
       RECOVERY_PROFILE_EXPORT=ath_dos_recovery_profile
       nasm -DRECOVERY_CLIENT=1 -DAUTO_RECOVERY_CLIENT=1 -f bin -o out/ATHAUTO.COM crates/ferric-ath-provider/asm/athconn.asm
       python3 scripts/check_asm_purity.py --athauto-tsc crates/ferric-ath-provider/asm/athauto_tsc.inc ;;
    *) echo "Invalid automatic foreground review mode" >&2; exit 2 ;;
esac
cargo build --release -p ferric-ath-provider --target targets/i386-unknown-none.json "$@"

LIB_A="target/i386-unknown-none/release/libferric_ath_provider.a"
JLM_RUST_OBJ="${OUT_DIR}/ferric_ath_provider_jlm.o"
JLM_RUST_COFF="${OUT_DIR}/ferric_ath_provider_jlm_coff.obj"
JLM_STUB_OBJ="${OUT_DIR}/ath_jlm_stub.obj"
JLM_DLL="${OUT_DIR}/ATH5K.DLL"
JLM_PX="${OUT_DIR}/ATH5K.JLM"

echo "[ferric-ath-provider] 2/5 Partial-linking Rust object and verifying 386 purity..."
ld -m elf_i386 -r --gc-sections -T crates/gate1-svc/jlm_merge.ld     -u ath_version -u ath_probe -u ath_shutdown -u ath_query -u ath_trace -u ath_map_trace -u ath_positive_control -u ath_localize -u ath_dma_start -u ath_scan -u ath_connect_internal -u ath_send_internal -u ath_receive_internal -u ath_irq_ack -u ath_irq_enable -u ath_timer_tick -u ath_packet_api -u ath_upcall_next -u ath_upcall_after -u ath_packet_busy -u ath_packet_ready -u ath_stub_validate -u ath_dos_scan -u ath_dos_connect -u ath_connect_policy -u ath_disconnect -u ath_connection_state -u ath_arena_check -u ath_image_retained -u ath_prepare_only ${NET_DIAG_EXPORT:+-u "$NET_DIAG_EXPORT"} ${REJOIN_EXPORT:+-u "$REJOIN_EXPORT"} ${RECOVERY_EXPORT:+-u "$RECOVERY_EXPORT"} ${RECOVERY_GENERATION_EXPORT:+-u "$RECOVERY_GENERATION_EXPORT"} ${RECOVERY_PROFILE_EXPORT:+-u "$RECOVERY_PROFILE_EXPORT"} "${LIB_A}" -o "${JLM_RUST_OBJ}"
python3 scripts/check_386_purity.py --require-code "${JLM_RUST_OBJ}"

echo "[ferric-ath-provider] 3/5 Converting ELF32->COFF and assembling ath_jlm.asm..."
python3 crates/gate1-svc/elf32_to_coff.py "${JLM_RUST_OBJ}" "${JLM_RUST_COFF}"
case "${FERRIC_PACKET_BENCH:-0}" in
    0) set -- ;;
    1) test "${FERRIC_CONNECT_CHECKPOINTS:-0}:${FERRIC_RETAINED_BENCH:-0}" = 1:1
       nasm -f bin -o out/ATHPKT.COM crates/ferric-ath-provider/asm/athpkt.asm
       python3 scripts/check_asm_purity.py crates/ferric-ath-provider/asm/athpkt.asm
       set -- -DPACKET_BENCH=1 ;;
    *) echo "Invalid packet bench mode" >&2; exit 2 ;;
esac
if [ "${FERRIC_PACKET_TELEMETRY:-0}" = 1 ]; then set -- "$@" -DPACKET_TELEMETRY=1; fi
if [ "${FERRIC_RECONNECT_BENCH:-0}" = 1 ]; then set -- "$@" -DRECONNECT_BENCH=1; fi
if [ "${FERRIC_FOREGROUND_RECOVERY_REVIEW:-0}" = 1 ]; then set -- "$@" -DFOREGROUND_RECOVERY_REVIEW=1; fi
if [ "${FERRIC_FOREGROUND_AUTO_REVIEW:-0}" = 1 ]; then set -- "$@" -DFOREGROUND_AUTO_REVIEW=1; fi
nasm "$@" -f win32 -o "${JLM_STUB_OBJ}" crates/ferric-ath-provider/asm/ath_jlm.asm
python3 scripts/check_asm_purity.py crates/ferric-ath-provider/asm/ath_jlm.asm crates/ferric-ath-provider/asm/athstub.asm crates/ferric-ath-provider/asm/athdiag.asm crates/ferric-ath-provider/asm/athprobe.asm crates/ferric-ath-provider/asm/mmioctrl.asm crates/ferric-ath-provider/asm/maplocal.asm crates/ferric-ath-provider/asm/athinit.asm crates/ferric-ath-provider/asm/athscan.asm crates/ferric-ath-provider/asm/athconn.asm crates/ferric-ath-provider/asm/athstop.asm crates/ferric-ath-provider/asm/athdisc.asm crates/ferric-ath-provider/asm/athstate.asm crates/ferric-ath-provider/asm/athmem.asm crates/ferric-ath-provider/asm/pcievid.asm crates/ferric-ath-provider/asm/pnpevid.asm crates/ferric-ath-provider/asm/athprep.asm

echo "[ferric-ath-provider] 4/5 Linking relocatable PE32 JLM out/ATH5K.DLL and PX-patching..."
wlink format windows nt dll runtime native     file "${JLM_STUB_OBJ},${JLM_RUST_COFF}"     name "${JLM_DLL}"     option start=DllMain,quiet     export _ddb.1
python3 - "${JLM_DLL}" "${JLM_PX}" <<'PY'
import struct, sys
data = bytearray(open(sys.argv[1], "rb").read())
pe_off = struct.unpack_from("<I", data, 0x3C)[0]
assert data[pe_off : pe_off + 4] == b"PE\x00\x00", f"unexpected PE sig at {pe_off:#x}"
data[pe_off : pe_off + 4] = b"PX\x00\x00"
open(sys.argv[2], "wb").write(data)
PY

echo "[ferric-ath-provider] 5/5 Verifying read-only guardrail..."
python3 scripts/check_readonly.py crates/ferric-ath-provider
python3 scripts/check_readonly.py --disasm "${JLM_DLL}"

JLM_SIZE="$(wc -c < "${JLM_PX}")"
echo "[ferric-ath-provider] Built ${JLM_PX} (${JLM_SIZE} B, PX-patched)"
sha256sum "${JLM_DLL}" "${JLM_PX}"
