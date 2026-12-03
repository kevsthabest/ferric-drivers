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

## QEMU loader smoke

Build the standalone modules and integrated core as above. Use [FreeDOS 1.4 Floppy Edition](https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/distributions/1.4/) (`144m/x86BOOT.img`) and a matching [FreeDOS Jemm package](https://www.ibiblio.org/pub/micro/pc-stuff/freedos/files/repositories/1.4/base/) for JEMMEX/JLOAD. The script copies the input image, boots offline, and compares the ordered COM1 transcript with the expected results.

```sh
python3 -B scripts/qemu_cardbus_jemm_smoke.py \
  --boot-floppy /path/to/144m/x86BOOT.img \
  --jemm-zip /path/to/jemm.zip
```

Verified with QEMU 10.0.13, FreeDOS 1.4 and Jemm 5.86. Input SHA-256: boot image `552f7cbb0625960c050a3e682a4d2121cc2ffdfa9dc9d592ccd49edf179333dc`, Jemm ZIP `c67daebcd8f64e5977d1b2538a8c68d9ef8078cce6f9641f4469cc1b6dd96165`. Missing FRES, both mutual exclusion orders, unload/reload and no-ToPIC preflight refusal passed. The no-ToPIC guest never powers a socket or enters the managed waits, so this does not qualify IRQ delivery, retained-session detach, or the physical C4.12 path.

## Remaining acceptance

1. Use a separate emulator fixture to exercise Jemm's managed Yield, nested reentry refusal, and retained-session JLOAD detach refusal. Do not infer these from the no-ToPIC smoke.
2. Review and port ATH5K separately after the CardBus ABI and cleanup boundary is accepted.
3. Physical qualification is separate and not authorized by these software results. A future approved run needs a confirmed boot profile, pinned build/artifact, and the controller's reviewed rollback and evidence gates.
