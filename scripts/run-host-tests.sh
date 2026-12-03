#!/bin/sh
set -eu

# Cargo discovers config from the working directory, not the manifest.
# Run outside the repo to avoid its i386 build-std settings, while testing
# the actual workspace (including shared source paths and the lockfile).

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"

# Fall back to the standard rustup location when cargo is not on PATH.
if ! command -v cargo >/dev/null 2>&1 && [ -x "${HOME}/.cargo/bin/cargo" ]; then
    PATH="${HOME}/.cargo/bin:${PATH}"
    export PATH
fi

# Respect the toolchain channel pinned in rust-toolchain.toml: the
# scratch working directory lives outside the repo, so rustup would not
# discover the pin on its own.
TOOLCHAIN_CHANNEL="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "${ROOT_DIR}/rust-toolchain.toml" | head -n 1)"
if [ -n "${TOOLCHAIN_CHANNEL}" ]; then
    RUSTUP_TOOLCHAIN="${TOOLCHAIN_CHANNEL}"
    export RUSTUP_TOOLCHAIN
fi

TMP_DIR="$(mktemp -d /tmp/ferric-host-tests.XXXXXX)"
cleanup() {
    rm -rf "${TMP_DIR}"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "[host-tests] Running serial host library tests (toolchain: ${TOOLCHAIN_CHANNEL:-default})..."
cd "${TMP_DIR}"
# OHCI tests share simulated controller state; parallel execution can race.
export RUST_TEST_THREADS=1
cargo test --locked --manifest-path "${ROOT_DIR}/Cargo.toml" \
    --target-dir "${TMP_DIR}/target" --workspace --lib "$@"
