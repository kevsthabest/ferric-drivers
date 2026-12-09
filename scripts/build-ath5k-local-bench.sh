#!/bin/sh
# Hosted only. Compile lab modules in an isolated build tree. No boot media,
# profiles, physical runner, credentials or deployment.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
output="$PWD/out"
if [ "${FERRIC_AUTO_BEACON:-0}" = 1 ]; then
    test "${FERRIC_CONNECT_CHECKPOINTS:-0}:${FERRIC_PACKET_BENCH:-0}:${FERRIC_PACKET_TELEMETRY:-0}" = 1:1:1
fi
case "${FERRIC_CONNECT_CHECKPOINTS:-0}:${FERRIC_PACKET_BENCH:-0}" in
    0:0) bundle=ATH5K-LOCAL-BENCH-REVIEW; logdir=ath5k-local-bench-qemu ;;
    1:0) bundle=ATH5K-CHECKPOINT-REVIEW; logdir=ath5k-checkpoint-qemu ;;
    1:1) case "${FERRIC_PACKET_TELEMETRY:-0}" in
            0) bundle=ATH5K-PACKET-REVIEW; logdir=ath5k-packet-qemu ;;
            1) case "${FERRIC_AUTO_BEACON:-0}" in
                    0) bundle=ATH5K-PACKET-TELEMETRY-REVIEW; logdir=ath5k-packet-telemetry-qemu ;;
                    1) bundle=ATH5K-AUTO-PACKET-REVIEW; logdir=ath5k-auto-packet-qemu ;;
                    *) exit 2 ;;
               esac ;;
            *) exit 2 ;;
         esac ;;
    *) echo "Invalid checkpoint build mode" >&2; exit 2 ;;
esac
if [ "${FERRIC_RECONNECT_BENCH:-0}" = 1 ]; then
    test "${FERRIC_AUTO_BEACON:-0}:${FERRIC_CONNECT_CHECKPOINTS:-0}:${FERRIC_PACKET_BENCH:-0}:${FERRIC_PACKET_TELEMETRY:-0}" = 1:1:1:1
    bundle=ATH5K-RECONNECT-REVIEW
    logdir=ath5k-reconnect-qemu
fi
# The default production build must have completed first.
for name in FRES.JLM FD01CHK.COM CBPROBE.COM; do test -s "$output/$name"; done
mkdir -p "$tmp/build" "$tmp/stage"
tar --exclude=./.git --exclude=./target --exclude=./out -cf - . |
    tar -xf - -C "$tmp/build"
(
    cd "$tmp/build"
    export FERRIC_RETAINED_BENCH=1
    sh crates/ferric-cb-provider/build.sh
    sh crates/ferric-ath-provider/build.sh
    python3 scripts/normalize_pe_timestamp.py out/CARDBUS.JLM out/ATH5K.JLM
    if [ "${FERRIC_RECONNECT_BENCH:-0}" = 1 ]; then
        # The initial DOS client must be byte-identical to the #75 baseline.
        printf '%s  %s\n' 0b411acb0c3d3e2fe7b078024fe70b18ea416c95f99851960d88bb27ac827394 out/ATHCONN.COM | sha256sum -c -
    fi
)
# Never replace stock out/*.JLM. The bench modules are only distributed in
# their own named archive. An accidental identical build is not admissible.
for name in CARDBUS.JLM ATH5K.JLM; do
    test -s "$output/$name"
    if cmp -s "$tmp/build/out/$name" "$output/$name"; then
        echo "Lab module equals stock module: $name" >&2
        exit 1
    fi
done
for name in CARDBUS.JLM ATH5K.JLM CBSTART.COM ATHDIAG.COM ATHPROBE.COM ATHMEM.COM ATHSTATE.COM ATHCONN.COM ATHINIT.COM ATHDISC.COM; do
    cp "$tmp/build/out/$name" "$tmp/stage/$name"
done
for name in FRES.JLM FD01CHK.COM CBPROBE.COM; do
    cp "$output/$name" "$tmp/stage/$name"
done


# Include the stock files only in disposable QEMU input, not in the review ZIP.
# The no-card smoke proves refusal, not wireless association.
for name in FRES.JLM I8255X.JLM ETHINIT.COM NTEST.COM CBPROBE.COM WIFIGATE.BAT FD01CHK.COM FERRIC.JLM; do
    cp "$output/$name" "$tmp/build/out/$name"
done
(
    cd "$tmp/build"
    sh scripts/test-ethernet-qemu.sh
)
mkdir -p "$output/$logdir"
cp "$tmp/build"/out/ethernet-qemu/*.log "$output/$logdir/"
if [ "${FERRIC_PACKET_BENCH:-0}" = 1 ]; then
    rm "$tmp/stage/ATHDIAG.COM" "$tmp/stage/CBPROBE.COM"
    if [ "${FERRIC_RECONNECT_BENCH:-0}" = 1 ]; then
        cp "$tmp/build/out/ATHJOIN.COM" "$tmp/stage/ATHJOIN.COM"
    else
        rm "$tmp/stage/ATHDISC.COM"
    fi
    cp "$tmp/build/out/ATHPKT.COM" "$tmp/stage/ATHPKT.COM"
    if [ "${FERRIC_PACKET_TELEMETRY:-0}" = 1 ]; then
        cp "$tmp/build/out/ATHNET.COM" "$tmp/stage/ATHNET.COM"
        mode=packet-telemetry
        if [ "${FERRIC_AUTO_BEACON:-0}" = 1 ]; then mode=auto-packet; fi
        if [ "${FERRIC_RECONNECT_BENCH:-0}" = 1 ]; then mode=reconnect; fi
        python3 scripts/pack-ath5k-local-bench.py "$tmp/stage" "$output/$bundle.zip" "$mode"
    else
        python3 scripts/pack-ath5k-local-bench.py "$tmp/stage" "$output/$bundle.zip" packet
    fi
elif [ "${FERRIC_CONNECT_CHECKPOINTS:-0}" = 1 ]; then
    rm "$tmp/stage/ATHINIT.COM" "$tmp/stage/ATHDISC.COM" "$tmp/stage/ATHDIAG.COM" \
       "$tmp/stage/ATHSTATE.COM" "$tmp/stage/CBPROBE.COM"
    python3 scripts/pack-ath5k-local-bench.py "$tmp/stage" "$output/$bundle.zip" checkpoints
else
    python3 scripts/pack-ath5k-local-bench.py "$tmp/stage" "$output/$bundle.zip"
fi
