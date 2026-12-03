# Ferric Drivers handoff

## Review closeout

- {completed} The full serial host runner passed 325 library test executions on the CardBus slice; four timestamp tests passed, including no rewrite when a later input is invalid.
- {open} Stage I issue [#12](https://github.com/kevsthabest/ferric-drivers/issues/12) is a separate physical follow-up. The tested `d456efe` localization code demands bridge command 2 after CBSTART established 6. Stage I `bb6aab5` corrects that predicate; it has not been qualified on hardware. CBSTOP status 7 still needs a failed-step trace; retain resources on error and do not force-detach. No hardware changes or run authorized here.


## CardBus managed IRQ and unload fixture

- {completed} Ran the QEMU/Jemm loader smoke with the [runtime fixture](docs/cardbus-stage-i-integration.md#interrupt-and-retained-session-fixture) three times. A real emulated PIT IRQ ran inside production `cb_yield`, nested dispatch was refused, and IF-clear entry was blocked. JLOAD refused detach while the synthetic session was retained and again after the simulated failed CBSTOP. Successful CBSTOP made unload possible.
- {completed} Removing Yield or bypassing the detach guard in a scratch build made the smoke fail as expected. Production sources and production binaries are unchanged by the fixture; it is not a hardware release artifact.
- {open} The owner handles physical testing separately. For C4.12, keep the approved Stage I artifact/order separate from PR #7 and verify the boot profile and independent network path before staging. No DynaBook, AgentD, or EEPROM action from this branch.

## Luna review and C4.12 offline follow-up

- {completed} Checked the PCI status concern on the actual PR head. The original `0xfff8` mask already zeroed bits 31:16. Socket open/close now share an explicit 16-bit command write, with a mock W1C test proving pending status survives both updates.
- {completed} C4.12 bridge forwarding accepts command 6 only. Child-idle teardown accepts bridge command 6 in the active state or 2 during rollback, and retains resources on unexpected states. The tests cover all eight low-three-bit combinations and absent devices; the child DMA enable gate remains closed.
- {completed} 325 serial workspace library tests and three timestamp tests passed. The standalone i386 build and purity/guardrail checks passed. New CARDBUS.JLM SHA-256: `e12b0c38784a174257753e626490081c409ac5b0f4d02fbed5dd479346fba8f8`.
- {completed} The [repeatable QEMU/Jemm smoke](docs/cardbus-stage-i-integration.md#qemu-loader-smoke) passed missing-FRES, both load orders, unload/reload, and clean no-ToPIC refusal.
- At this point, managed IRQ and retained detach had not yet been exercised. Physical profile 5 qualification was parked; no DynaBook or AgentD action.

## CardBus review follow-up

- Replaced uninterrupted power-wait polling with Jemm's monitor-managed Yield. A port/config access must finish before yielding; nested provider calls are rejected while a long operation owns the session. With the DOS caller's IF clear, these operations refuse. JLOAD unload refuses any retained session; use explicit CBSTOP for shutdown.
- A powered or unreadable socket is rejected without socket writes. The transaction saves and readback-checks the ToPIC event mask and restores it before unmapping; failed restore keeps resources reserved. Clear only the defined W1C event bits.
- Failed reassertion marks the session unready but doesn't drop leases. It must clean up before it can accept a consumer again.
- Verified offline: 323 serial workspace library tests; i386 target modules and 386/asm purity checks. Both standalone rebuilds matched; current CARDBUS.JLM SHA-256 is `7db31acf6e641a1b2c8d883f691185852059a137e1a59421c640f618d4be92fd`. No Jemm runtime IRQ, emulator load/unload, or silicon test in this pass. C4.12 stays parked.

## Stage I: FRES + CardBus integration slice

- Base: current Drivers main `48ee94852c887ce827f42476c5a439b091d9f3b8`. Source: Stage I `bb6aab58a8a7b93ae9e09897f2091a19c402f2c1`.
- Ported `ferric-hw`, `ferric-res`, `ferric-cardbus`, and `ferric-cb-provider` in dependency order. `FRES.JLM` (FD07) owns resources; `CARDBUS.JLM` (FD09) depends on it. This slice adds the reverse FD09 refusal to integrated FERRIC: either load order must refuse overlap. It does not replace or remove the bundled path.
- Offline verification: 57 focused Rust tests; 320 full workspace library tests with one test thread; three timestamp tests. Built both standalone JLMs, both COM clients, and integrated FERRIC. The 386 / assembly purity and existing read-only guardrail checks passed. Rebuilding the standalone slice produced four byte-identical artifacts. The parallel whole-workspace run had one failure in an unchanged OHCI/gameport test; the serial run passed.
- No QEMU load/unload run and no DynaBook or AgentD action. C4.12 remains parked: the maintainer reported the profile 5 EEPROM issue again. This branch is not a new hardware order.

Standalone SHA-256 values from the two matching builds of the original port (before review fixes):

| Artifact | SHA-256 |
| --- | --- |
| FRES.JLM | `e789f194b2ba56c4790a725b5338450db0fb713d9fdd2238039143d865ec595f` |
| CARDBUS.JLM | `96f3b74d395aaa8183951783018683d331604e06ebf110e03ce710e422d4d4cb` |
| CBSTART.COM | `4aecf9901735c4c9aaa3604f7251c7998142c09d19cc0dad06db0c38a350173c` |
| CBSTOP.COM | `f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8` |

These are local build digests, not a pinned qualification artifact. Next: emulator load/unload and conflict tests with no physical device; then review the separate ATH5K client port. See the [Stage I CardBus integration plan](docs/cardbus-stage-i-integration.md).

## Standalone Ethernet integration slice

- {completed} Ported Stage I Ethernet from `bb6aab58a8a7b93ae9e09897f2091a19c402f2c1`
  onto the existing FRES/CardBus slice. The integrated Ethernet implementation
  and default boot profiles are unchanged. The integrated core and FD08 now
  refuse either overlapping load order.
- {completed} 344 serial Rust library tests; i386 builds, purity and
  guardrails; and two byte-identical builds of the four standalone files.
  `I8255X.JLM` SHA-256:
  `d2606cb0858ec227157e8122aa0f564d2894e1f6e1d49194305508234f0c32fa`.
- {completed} Isolated FreeDOS/QEMU/Jemm smoke: real virtual ARP exchange,
  unload and reinstall, missing FRES/NIC, integrated mutual exclusion,
  and a shared FRES broker that stays loaded until both standalone
  providers are removed. No physical CardBus bridge was exercised.
- {open} Review before porting to FerricDOS. Physical Ethernet, shared IRQ
  with audio and C4.12 remain separate. No changes to the live DynaBook
  or its working profile. See [build and test notes](docs/drivers/ethernet.md#standalone-intel-8255x-provider-opt-in)
  and the [no-core migration plan](docs/no-core-migration.md).

- {completed} Review closeout: the full serial host runner passed 344 library test executions on the Ethernet stack. ETHINIT documents quarantine and the required reboot.
