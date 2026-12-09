# Standalone ATH5K: disconnect and reconnect without reboot

The minimum useful release on the DynaBook must connect, pass packets,
disconnect, and connect again in the same DOS boot. Always distinguish
disconnecting Wi-Fi from stopping or removing the driver.

## Reuse and limits

The integrated FERRIC disconnect does more than leave the AP: it sends
deauth, stops engines, resets the card, unlocks its DMA buffer, powers down
the socket, and restores the network facade. Reuse the shared AR2413,
WPA2 and packet code, not that combined teardown sequence. The standalone
association already takes its live RX cursor into packet mode rather
than resetting the ring at the association-to-data handoff.

Keep the CardBus claim, resident module, and exact DMA arena throughout a
normal disconnect/reconnect. Leave installed/configured boot media alone.
Begin with a reconnect to the same AP and channel; verify a different
AP/channel separately rather than treating it as equivalent. Full unload
or moving the arena is a separate operation and still needs proof it is
safe to release memory. A lost card or unprovable stop is a fault, not a
normal disconnect.

## Driver sequence

1. Hide packet service from clients first and refuse a transition while
   a callback owns a packet. Acknowledge or finish the outgoing transfer
   before touching its descriptor. Deauth is best effort only; it
   doesn't prove DMA ownership has returned.
2. Remove the old association and keys, preserve the owned RX ring and
   its cursor, and treat only completed descriptors as CPU-owned. Do not
   bulk-zero the retained ring or reuse an uncompleted descriptor. No
   request can deliver old packets while disconnected.
3. Reauthenticate with a fresh nonce and fresh keys; don't restore a
   saved packet number or replay window. The old RX backlog must be
   excluded from the new association before packet delivery resumes.
   In particular, a late frame already decrypted under a prior key
   must not pass simply because it has the same BSSID and the descriptor
   says OK. Demonstrate a receive boundary or authenticate under the
   new key before delivering a frame; the software CCMP implementation
   already exists, but is not wired to this candidate RX path.
4. Re-expose packet service only after key installation and a verified
   link. The test must prove real packet traffic before and after
   reconnect on the same boot, no traffic delivery while disconnected,
   and refusal on uncertain descriptor ownership. Do not qualify a
   reboot or a fresh DOS allocation as reconnect.

## Code in this increment

Standalone polled TX used to let an expired descriptor be overwritten
after QCU idle alone. It now requires DONE for any previously submitted
descriptor in the retained arena, even when a new Transport object is
constructed. No valid completion means no copy, descriptor rewrite or
submission. A successful descriptor completion is local ownership
evidence, not a general bridge drain or permission to release memory.

## Logical disconnect command

`ATHDISC.COM` uses FD0A verb 0x27. Status 0 is a clean logical disconnect
or no active session; 2 is an active callback; 5 means unsupported
resident; 7 is uncertain state (memory stays owned); 9 means no resident.
It never falls back to ATHSTOP. The disconnect retains
the RX cursor and original arena, and the subsequent association must
establish the receive boundary above before re-exposing the link.

The command gates packet delivery before validating TX retirement and
dropping the AID/key controls. It keeps existing DOS packet handles
registered so clients can release them while disconnected. The old WPA2
object is discarded and no keys from it are stored in the pause point.
This is not a promise of physical erasure from old stack locations.
No production DMA guard, existing FERRIC path, or boot profile changes.


## Receive boundary candidate

The software RX candidate authenticates original encrypted frames with
the new connection's key before delivery. Old unicast from the same AP
fails the new pairwise MIC. Broadcast is different: the AP may keep the
same GTK across reconnect, so an old broadcast may still authenticate.
The new supplicant accessor records the CCMP Key RSC only after
authenticating and unwrapping M3 or a later group-key message; the
candidate requires this floor for group RX and tracks it separately
from the pairwise packet number. No association with an unavailable
floor can use this receive path.

This is an offline check, not a change to active RX. The resident
adapter must prove the AR2413 supplies original ciphertext and MIC,
pair the floor with the exact accepted GTK, and retain any higher
observed floor if a GTK is reused. Wire authenticated group-key rotation
before use. The first software path only covers legacy non-QoS,
unfragmented Data frames; the existing integrated path is unchanged.


## Gated resident reconnect

With compatible modules the new ATHCONN policy result 4 reserves no
new DOS memory. The caller sends the credentials and external fresh
nonce with segment zero; it exits normally even after success or an
uncertain response, because the prior resident still owns the arena.
The original allocator path is unchanged. The resident rejects a
different AP/channel/region, requires the parked RX cursor and retired
TX slot, authenticates again, and leaves its existing packet registration
in place. Software receive carries forward the higher replay floor for
the same GTK when known and applies it at group rekey.

The build still refuses live use: raw reconnect and production DMA are
gated off. The ready-format gate must prove the NIC delivers original
ciphertext and the MIC together, the allocation remains physically
contiguous and retained, and a fresh unpredictable nonce is supplied.
This first attempt does not roam; after an uncertain failure it does
not rearm the ring or automatically retry.


## Review tools

Hosted builds generate `ATH5K-OFFLINE-REVIEW.zip` with an exact file
list and `SHA256.TXT`. It excludes the integrated driver, private seed
and boot commands. `ATHSTATE` is read-only and names the resident's
phase plus the closed DMA gate; it isn't a test of card responsiveness.
The host seed tool refuses overwrite and never prints a seed. Supply
32 bytes of fresh secret entropy before each module load; reconnect in
that load uses a new derived nonce without replacing the seed file.


## Image-owned memory candidate

`ATHMEM` verifies that the aligned 16 KiB inside ATH5K's resident image
maps to four consecutive writable supervisor pages on the supported
JLOAD version. It never accepts an address from DOS, reads packet RAM
or programs bus mastering. It reports only a verdict. The allocator now has a gated path to consume the same fixed region.
The original standalone gates still forbid live DMA. A physically
contiguous snapshot at startup does not make full unload safe.


## Retain the owner through disconnect and reconnect

The image-owned initial-connect mode does not allocate, free or stay
resident in DOS. The resident checks its own region when starting,
disconnecting and rejoining. A changed mapping refuses before descriptor
access. Once claimed, a logical disconnect keeps both the resident and
CardBus claim in place. Full ATHSTOP and ordinary JLOAD detach refuse
before dropping packet hooks or the bridge claim; neither operator
force-unload nor hot removal is part of a test.

The minimum test menu is an opt-in isolated boot with a local console
and separately controlled wired link, not a default entry. It must run
only reviewed, pinned binaries. Verify ATHMEM, connect, pass Wi-Fi traffic,
disconnect without release, reconnect on the same AP/channel and pass
Wi-Fi traffic again. A separate exact hardware order is required before
an image that can enable DMA is built for dispatch. Keep the existing
working profile untouched.


## First association requires an active probe

`CBSTART` readies the CardBus bridge. `ATHPROBE` then probes slot zero
and leaves the ATH5K resident ready for `ATHCONN`; it does not start
DMA. `ATHDIAG` deliberately tears down its temporary probe, so a
stage-4 diagnostic line is not evidence of current connection readiness.
A query error, an unprobed driver and a policy refusal have distinct
console messages and never prompt for credentials.
