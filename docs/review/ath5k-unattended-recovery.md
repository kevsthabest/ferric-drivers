# Standalone ATH5K: unattended rejoin review

Offline only. This is not a DOS build, a resident change, or a request to run the DynaBook. Keep preview PR #79, Option 1, and the existing connect and rejoin commands unchanged.

## What is known

The #87 preview passed manual park/rejoin and checksum-verified transfers. A separate soak lost the link once and then hit the existing ATHCONN retention guard; a reboot restored it. See [the recorded soak](https://github.com/kevsthabest/ferric-drivers/pull/87#issuecomment-7571074275). This does not establish why the link was lost or show that the observed retained state was recoverable.

At the pinned preview head, `ath_connection_state` reports software state; “connected” alone cannot establish current RF liveness. `ath_disconnect` constructs a parked state only after the existing checks and verified park. `ath_reconnect` requires that exact parked state, matching endpoint and region, and a fresh nonce; a failed resume leaves a retained fault. Do not substitute “not sending packets,” a DHCP failure, a raw status 7, or an unqualified idle timer for any of those gates.

## Smallest useful candidate

- Use a separately opted-in foreground service point, not a timer/IRQ handler or packet callback. Identify reliable same-peer loss evidence first; a user-requested disconnect must never be treated as a loss. No change to the preview until that evidence and a compatible foreground service point are available.
- Use the existing park and same-BSSID/channel rejoin. Confirm no packet callback is active and hold packet delivery offline through the attempt. Do not reinitialize CardBus, override retention, free buffers, change the interrupt owner, or silently scan for a different AP. Design explicit session-scoped credential and fresh nonce handling before connecting this to a live driver; never log or persist passphrases or nonces.
- Try at most once in the first candidate. Stop on ambiguous park, wrong endpoint, invalid arena, unavailable credentials or entropy, or failed/ambiguous rejoin. Report that case clearly instead of calling it recoverable. A successful rejoin does not restore an already-broken application TCP session.
- The included [offline reducer](ath5k-recovery-policy.rs) models only the allowed transitions. `ConfirmedPeerLoss`, `ParkVerified`, `FreshAttemptReady`, and `RejoinVerified` are inputs that an eventual adapter must substantiate; the model does not generate them. Invoke `rustc --edition=2021 --test docs/review/ath5k-recovery-policy.rs -o /tmp/ath5k-recovery-test` and run the output (five host tests).

## Acceptance for a later hardware candidate

After an emulator/host-tested adapter and a separate isolated boot are ready, use the owner's AP to test a brief interruption. Expect a distinguishable loss, verified park, one fresh same-peer rejoin, the same packet-driver registration, and gateway ping or a new transfer without reboot. Negative controls: traffic idle does not trigger, explicit disconnect stays disconnected, AP remains down ends after one attempt, and non-parkable retained faults do not dispatch rejoin. Do not use the current working profile for these tests.
