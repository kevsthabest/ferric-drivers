#!/bin/sh
# PCI configuration writes occur in QTest on a disposable, CPU-stopped VM only.
set -eu
cd "$(dirname "$0")/.."
timeout 45s sh scripts/run-host-tests.sh ehci_bar::qtest::cold_bar -- --ignored --nocapture
