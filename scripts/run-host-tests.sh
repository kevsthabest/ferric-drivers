#!/bin/sh
set -eu

# Run the abi, ferric-vbe, ferric-ehci, ferric-usb-core and ferric-usb-host host test suites.
#
# The workspace .cargo/config.toml pins every Cargo invocation to the
# custom i386 target and its build-std core, which is what the JLM
# builds need but leaves no std/test crates for host tests. Copy the
# crates into a throwaway workspace outside this tree (so the
# config does not follow) and run the suites there with the pinned
# toolchain from rust-toolchain.toml.

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"

# Fall back to the standard rustup location when cargo is not on PATH.
if ! command -v cargo >/dev/null 2>&1 && [ -x "${HOME}/.cargo/bin/cargo" ]; then
    PATH="${HOME}/.cargo/bin:${PATH}"
    export PATH
fi

# Respect the toolchain channel pinned in rust-toolchain.toml: the
# temporary workspace lives outside the repo, so rustup would not
# discover the pin on its own.
TOOLCHAIN_CHANNEL="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "${ROOT_DIR}/rust-toolchain.toml" | head -n 1)"
if [ -n "${TOOLCHAIN_CHANNEL}" ]; then
    RUSTUP_TOOLCHAIN="${TOOLCHAIN_CHANNEL}"
    export RUSTUP_TOOLCHAIN
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/ferric-host-tests.XXXXXX")"
cleanup() {
    rm -rf "${TMP_DIR}"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p "${TMP_DIR}/crates"
cp -R "${ROOT_DIR}/crates/abi" "${TMP_DIR}/crates/abi"
cp -R "${ROOT_DIR}/crates/ferric-ntfs" "${TMP_DIR}/crates/ferric-ntfs"
cp -R "${ROOT_DIR}/crates/ferric-exfat" "${TMP_DIR}/crates/ferric-exfat"
cp -R "${ROOT_DIR}/crates/ferric-exfat-usb" "${TMP_DIR}/crates/ferric-exfat-usb"
cp -R "${ROOT_DIR}/crates/ferric-vbe" "${TMP_DIR}/crates/ferric-vbe"
cp -R "${ROOT_DIR}/crates/ferric-ehci" "${TMP_DIR}/crates/ferric-ehci"
cp -R "${ROOT_DIR}/crates/ferric-usb-core" "${TMP_DIR}/crates/ferric-usb-core"
cp -R "${ROOT_DIR}/crates/ferric-usb-host" "${TMP_DIR}/crates/ferric-usb-host"

cat > "${TMP_DIR}/Cargo.toml" <<'EOF'
[workspace]
resolver = "2"
members = ["crates/abi", "crates/ferric-ntfs", "crates/ferric-exfat", "crates/ferric-exfat-usb", "crates/ferric-vbe", "crates/ferric-usb-core", "crates/ferric-ehci", "crates/ferric-usb-host"]

[workspace.package]
edition = "2024"
license = "GPL-2.0-or-later"
version = "0.1.0"

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
EOF

echo "[host-tests] Running abi + ferric-ntfs + ferric-exfat + ferric-exfat-usb + ferric-vbe + ferric-usb-core + ferric-ehci + ferric-usb-host host tests (toolchain: ${TOOLCHAIN_CHANNEL:-default})..."
cd "${TMP_DIR}"
cargo test -p abi -p ferric-ntfs -p ferric-exfat -p ferric-exfat-usb -p ferric-vbe -p ferric-usb-core -p ferric-ehci -p ferric-usb-host "$@"
