# Ferric Drivers handoff

## Stage I: FRES + CardBus integration slice

- Base: current Drivers main `48ee94852c887ce827f42476c5a439b091d9f3b8`. Source: Stage I `bb6aab58a8a7b93ae9e09897f2091a19c402f2c1`.
- Ported `ferric-hw`, `ferric-res`, `ferric-cardbus`, and `ferric-cb-provider` in dependency order. `FRES.JLM` (FD07) owns resources; `CARDBUS.JLM` (FD09) depends on it. This slice adds the reverse FD09 refusal to integrated FERRIC: either load order must refuse overlap. It does not replace or remove the bundled path.
- Offline verification: 57 focused Rust tests; 320 full workspace library tests with one test thread; three timestamp tests. Built both standalone JLMs, both COM clients, and integrated FERRIC. The 386 / assembly purity and existing read-only guardrail checks passed. Rebuilding the standalone slice produced four byte-identical artifacts. The parallel whole-workspace run had one failure in an unchanged OHCI/gameport test; the serial run passed.
- No QEMU load/unload run and no DynaBook or AgentD action. C4.12 remains parked: the maintainer reported the profile 5 EEPROM issue again. This branch is not a new hardware order.

Final standalone SHA-256 values from the two matching builds:

| Artifact | SHA-256 |
| --- | --- |
| FRES.JLM | `e789f194b2ba56c4790a725b5338450db0fb713d9fdd2238039143d865ec595f` |
| CARDBUS.JLM | `96f3b74d395aaa8183951783018683d331604e06ebf110e03ce710e422d4d4cb` |
| CBSTART.COM | `4aecf9901735c4c9aaa3604f7251c7998142c09d19cc0dad06db0c38a350173c` |
| CBSTOP.COM | `f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8` |

These are local build digests, not a pinned qualification artifact. Next: emulator load/unload and conflict tests with no physical device; then review the separate ATH5K client port. See [PLANS.md](PLANS.md).
