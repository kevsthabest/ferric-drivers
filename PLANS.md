# Stage I integration onto main

This is a smaller integration slice than [Stage I draft #1](https://github.com/kevsthabest/ferric-drivers/pull/1). It ports FRES and CardBus only. The existing default boot path, ATH5K, standalone Ethernet, SD and graphics remain unchanged outside the reciprocal CardBus coexistence guard. Do not use this branch to run C4.12 or replace a known-good DOS profile.

## Offline reproducibility

Use the repository's pinned Rust nightly with rust-src, NASM, GNU binutils, Python, and OpenWatcom. From the checkout:

```sh
sh scripts/build-cardbus.sh
sh crates/gate1-svc/build.sh
python3 -B -m unittest scripts.test_normalize_pe_timestamp
```

For host tests, run Cargo from outside the checkout so the DOS target config does not select the freestanding target. Supply the checkout's absolute manifest path and use the pinned nightly:

```sh
cargo +nightly-2026-11-20 test --offline --locked \
  --manifest-path /absolute/path/to/ferric-drivers/Cargo.toml \
  --workspace --lib -- --test-threads=1
```

## Remaining acceptance

1. In a disposable emulator image, verify missing FRES refusal, mutual exclusion with the integrated core in either load order, and reverse unload. Check that a live or retained provider refuses JLOAD detach until an explicit CBSTOP completes, and verify Jemm's managed Yield and reentry refusal independently of physical bridge qualification. On an emulator without the target CardBus bridge, verify clean no-device refusal; don't turn that into a bridge hardware pass.
2. Review and port ATH5K separately after the CardBus ABI and cleanup boundary is accepted.
3. Physical qualification is separate and not authorized by these software results. A future approved run needs a confirmed boot profile, pinned build/artifact, and the controller's reviewed rollback and evidence gates.
