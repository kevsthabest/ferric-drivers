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

No live command, DMA guard, existing FERRIC path or boot profile changes
in this increment. The resident link transition and receive boundary
remain to be implemented and tested before a laptop trial.
