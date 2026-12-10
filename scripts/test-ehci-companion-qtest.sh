#!/bin/sh
# Test separate root hubs of one shared controller tree in a paused QEMU.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
truncate -s 4M "$tmp/disk.img"
FERRIC_QEMU_ROUTE_DISK="$tmp/disk.img" timeout 45s sh scripts/run-host-tests.sh ehci_companion_qtest -- --ignored --nocapture
