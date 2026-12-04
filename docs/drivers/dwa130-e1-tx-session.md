# DWA-130 E1: transmit session and simulated EHCI ownership

The existing RTL8712 USB session now wraps a prepared baseline Wi-Fi frame,
checks the active session, pinned endpoint profile and provider size limit
before submission, and sends one exact-length bulk OUT request. Its caller's
scratch is not controller-owned: the provider is responsible for copying into
separate, stable backing storage before publication. A local validation or
framing error does not poison the session. Short or ambiguous completion
retains the lease and blocks a retry until the existing stop path completes.
Success denotes USB delivery only, not an RF acknowledgement.

The host fixture exercises the real RTL8712 session, EHCI bulk descriptor
planner and EHCI retirement gate together. Its register observations and
lease are simulated. An exact result is collected after retirement. A stale
async-advance bit does not permit reclaiming the staging copy, resubmitting,
or releasing the lease. A later fresh acknowledgement permits cleanup, but
the faulted session stays closed. Capacity checks and unsupported frames
never publish a descriptor. An intentionally removed session precheck was
caught by the test for leaving the caller's scratch untouched after failure.

There is still no resident RTL8712 provider. Before any physical traffic
test, supply real broker identity/generation, endpoint mapping from a captured
adapter, stable DMA allocation, and ordered EHCI publication/unlink. Test
those separately from firmware startup and the existing ATH5K profile.
