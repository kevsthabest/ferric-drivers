#!/bin/sh
# Run inside the repository's pinned Docker build container.
set -eu
cd "$(dirname "$0")/.."
for crate in ferric-res ferric-cb-provider ferric-ath-provider ferric-ethernet gate1-svc ferric-exfat ferric-ntfs ferric-vbe ferric-pmu ferric-sd cbprobe; do
    sh "crates/$crate/build.sh"
done

# wlink writes wall-clock COFF timestamps; normalize every resident module before hashing or upload.
python3 scripts/normalize_pe_timestamp.py out/*.JLM

# External VSBHDA dependencies are intentionally not part of this build.
for artifact in FRES.JLM CARDBUS.JLM CBSTART.COM CBSTOP.COM FD01CHK.COM PCIEVID.COM PNPEVID.COM ATH5K.JLM ATHDIAG.COM ATHPROBE.COM ATHINIT.COM ATHSCAN.COM ATHCONN.COM ATHSTATE.COM ATHMEM.COM ATHDISC.COM ATHSTOP.COM I8255X.JLM ETHINIT.COM FERRIC.JLM EXFAT.JLM NTFS.JLM VBE.JLM PMU.JLM TOSHSD.JLM NETINIT.COM SDPROBE.COM PWRCTL.COM; do
    test -s "out/$artifact"
done
sha256sum out/ATH5K.JLM out/CARDBUS.JLM out/I8255X.JLM out/ETHINIT.COM out/FRES.JLM out/FERRIC.JLM out/EXFAT.JLM out/NTFS.JLM out/VBE.JLM out/PMU.JLM out/TOSHSD.JLM

# Exact source-side handoff for the C4.12 coordinator.
sha256sum out/FRES.JLM out/CARDBUS.JLM out/ATH5K.JLM out/CBSTART.COM out/CBSTOP.COM \
    out/CBPROBE.COM out/PCIEVID.COM out/MAPLOCAL.COM out/FD01CHK.COM

# Review bundle only; no boot media, private seeds, or automatic execution.
python3 scripts/pack-ath5k-review.py
