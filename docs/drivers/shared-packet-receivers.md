# Shared DOS packet receiver policy

The first shared packet-driver slice extracts receiver registration, release
and frame routing from standalone ATH5K into `ferric-packet`. The DWA-130 E1
backend can use the same library when ready. This is not a new stack or a
mandatory resident module. The current integrated Ferric-DOS driver is
unchanged and is not being replaced during a hardware run.

- Keep the existing one-based external handles, wildcard/exact filter
  conflict priority, and the guard against releasing the active callback.
- Preserve legacy modes 1–3 (disabled, individual-only, or individual plus
  broadcast). Keep the existing Ethernet frame size bounds, on-wire
  EtherType comparison and rejection of non-broadcast multicast.
- Keep raw Jemm callback invocation, far-pointer and DMA/stub exclusions,
  incumbent packet-vector policy, link state, and statistics in the
  resident provider. This library doesn't dereference client memory or
  change a DDB ID or API verb.

{completed} Standalone ATH5K draft uses the first shared library slice in
place of its inline table and filter policy. Host coverage verifies filter
conflicts, handle lifetime, and receive mode. No test on physical hardware.

{open} Add DWA as the second consumer when its packet data path exists.
Compare the remaining packet API behavior before extracting other parts;
do not implement a second facade or relax either backend's resource guards.

## Receive callback lifecycle

The follow-up also shares the existing Crynwr two-stage receive callback:
ask the client for a buffer, validate and copy once, then notify the client.
The registration stays busy through both stages. A rejected destination
never receives the second callback. The standalone ATH5K shim still packs
the same DOS callback words, validates the far pointer against its own
memory exclusions, performs the copy, updates statistics and invokes Jemm.
The shared state never touches DOS memory. DWA is not yet a consumer.

## DOS client buffer bounds

Use shared checked span arithmetic for DOS packet requests and receive
callbacks. Keep the existing conventional-memory limits and segment-wrap
rule and compare end-exclusive protected ranges, so adjacent bytes remain
valid. Standalone ATH5K still supplies its own DMA allocation and callback
stub exclusions, and retains every raw read, write and copy at the shim.
The shared helper verifies address geometry only; it does not attest to
DOS ownership, Jemm mappings, or DMA safety. Keep the DWA USB provider's
own protected ranges when it later adopts this helper.

Host tests compare the accepted/refused boundary cases to the old standalone
calculation, verify partial overlap and adjacent bytes for both protected
ranges, and refuse malformed range lengths without unchecked addition.
No integrated or physical driver changes are implied.

### Standalone transmit and statistics

The Ethernet transmit policy and the seven Crynwr statistics words also live
in `ferric-packet`. A provider supplies a buffer validator and a submission
callback. The shared code never dereferences DOS addresses. ATH5K still owns
its link check, DOS memory exclusions, register ABI, DMA/queue handling, and
submission path. An eventual DWA provider can use the same policy with its
own buffer and USB lifecycle.

The order is observable and intentionally unchanged: invalid DOS spans return
`CANT_SEND` without counting a transmit error; once the span is valid, a frame
outside 14–1514 bytes or a provider refusal counts one error. Only provider
acceptance counts outbound packets and bytes. Acceptance is not proof of
delivery. Receive counters still count completed copies or drops exactly at
the previous boundary. The seven little-endian 32-bit DOS words, including the
formerly unused inbound error slot, keep their original order and wrapping.

### Shared packet service

The common service owns the receiver table, receive mode, counters and one
frame buffer. While a DOS callback owns that frame it will not poll hardware;
a successfully copied frame still gets its completion callback if the link
has dropped. The in-flight handle stays pinned through completion. Releasing
another handle is allowed, and releasing the old handle when the callback is
finished does not require an active link. The resident shim still owns Crynwr
registers, link readiness, DOS memory validation and the device I/O.
