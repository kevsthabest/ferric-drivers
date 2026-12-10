#!/bin/sh
# SeaBIOS for disposable QEMU only: ordinary PCI assignment, no USB bring-up.
set -eu
out="${1:?absolute output file required}"
case "$out" in /*) ;; *) echo "use an absolute BIOS output path" >&2; exit 2;; esac
src="$(mktemp -d)"
trap 'rm -rf "$src"' EXIT HUP INT TERM
cd "$src"
curl -fsSL https://codeload.github.com/coreboot/seabios/tar.gz/a6ed6b701f0a57db0569ab98b0661c12a6ec3ff8 -o seabios.tar.gz
echo 'bcd1870471d10c3fdd8ce7875545a1bad9c87f1ce69f283a15a7e803a414d9c2  seabios.tar.gz' | sha256sum -c -
tar xzf seabios.tar.gz --strip-components=1
printf 'CONFIG_USB=n\n' > .config
make olddefconfig
grep -qxF '# CONFIG_USB is not set' .config
make -j2
test -s out/bios.bin
cp out/bios.bin "$out"
