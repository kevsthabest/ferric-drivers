# Standalone CardBus + ATH5K preview for the DynaBook SS 2000M

This is the separate FreeDOS preview for the tested ToPIC CardBus and
D-Link DWL-G630 Rev C2 (AR2413) combination. It does not replace
`FERRIC.JLM`, turn on production DMA, qualify unload, or change any boot menu.
Use a separate local boot profile with JemmEx NOEMS and JLOAD. Keep the
known-good integrated profile as the fallback.

## Build and provenance

Build in the repository's pinned container:

```sh
docker build -t ferric-drivers-build .
docker run --rm -v "$PWD:/work" -w /work ferric-drivers-build \
  sh scripts/build-standalone-wifi-preview.sh
```

The opt-in build writes only `out/standalone-wifi-preview/ATH5K-RECONNECT-REVIEW.zip`
in the original checkout. It does not build or overwrite the default core.
See [the preview notes](../ath5k-reconnect.txt) for local setup, reconnect,
and recovery. Use the modem/router on the same selected 2.4 GHz WPA2-CCMP
channel; in ATHJOIN enter the BSSID as 12 hex digits, no colons.
Do not include a private seed or passphrase in logs or share the seed file.

The source baseline is [PR #78](https://github.com/kevsthabest/ferric-drivers/pull/78)
at `4263d8df6c235286ac368ddeb374a382c6960630`. The hardware-tested archive
is [artifact 16343948978](https://github.com/kevsthabest/ferric-drivers/actions/runs/48426105968/artifacts/16343948978)
(inner ZIP SHA-256 `43224f6abec8990bfd00cf16ab0f563f017ab1219422accd8dc160bb0acb9c50`).
The published evidence establishes first connect, DHCP, logical disconnect,
and same-boot rejoin with DHCP on the original packet driver. New binaries
are not automatically hardware-qualified. No hot unload, forced unload,
or retry after a retained failure.

## Setup at the local console

With no existing Ferric core, CardBus owner or packet driver active,
use `FD01CHK`, then JLOAD the matching FRES, CARDBUS and ATH5K modules,
in that order. Use a fresh private NONCE.BIN in the same isolated directory
(`scripts/make-ath5k-seed.py` on the host). Check `ATHMEM` before
`CBSTART`, run `ATHPROBE` once, and confirm `ATHSTATE` is probed, no link.
After `ATHCONN` succeeds, run `ATHINIT` once and check `ATHPKT`.
Run mTCP with a separate configuration on INT 60h, then verify traffic.
Stop at the first unexpected result; do not run the load sequence again
over an existing resident.
