# Power Management — ALi M7101 PMU (`PMU.JLM`)

Standalone Jemm Loadable Module (`PMU.JLM`, DDB `0xFD05`) for the **ALi M7101** Power Management Unit (`10B9:7101`), supporting both the ALi M1535D+ (`i2c-ali1535` layout, e.g. Toshiba DynaBook SS 2000M) and M1533/M1543 layouts.

No dependency on `FERRIC.JLM` — load it on its own under JemmEx/Jemm386:

```bat
JLOAD.EXE PMU.JLM
PWRCTL BATTERY
PWRCTL THROTTLE 4
PWRCTL BRIGHT 6
```

## Shared source, separate load paths

[`crates/ferric-pmu/src/m7101.rs`](../../crates/ferric-pmu/src/m7101.rs)
is the single source for both the standalone PMU and the compatibility
verbs in `FERRIC.JLM`. Each module keeps its existing I/O and delay
implementations. This is build-time reuse; the integrated path does not
load or require `PMU.JLM`.

Keep using the integrated PMU in existing boot profiles. Use the
standalone module in a separate profile without `FERRIC.JLM`. Sharing
source does not coordinate two live owners of the same controller.

## Capabilities & Verbs

- `AX=0x0000` — Ping / version (`AX=0x0001`, `BX=0xFD05`).
- `AX=0x0039` — Query Smart Battery System (SBS v1.1 over SMBus addr `0x0B`), CPU clock throttle duty, and LCD CCFT backlight level.
- `AX=0x003A` — Set ACPI `P_CNTRL` CPU clock throttling (`BX=0` off, `1..7` duty/8).
- `AX=0x003B` — Set LCD CCFT backlight PWM (`BX=0` off, `1..7` PWM, `8` max).

Client: **`PWRCTL.COM`** (checks `0xFD05` `PMU.JLM` first, falling back to `0xFD01` `FERRIC.JLM`).

## Build

```sh
sh crates/ferric-pmu/build.sh
```
Produces `out/PMU.JLM` (386-pure, zero storage writes).

## Consolidation handoff

- {completed} The two M7101 implementations on the base revision were
  byte-identical at source level; both build paths now use the standalone
  copy. Kept the existing DDBs, verbs, boot profiles, and timing adapters.
  The integrated build explicitly scans the relocated PMU source.
- {completed} `sh scripts/run-host-tests.sh` reported 263 passing Rust library
  test executions. The 260 source tests include three in `m7101.rs`
  that run in both `ferric-pmu` and `gate1-svc`. Both i386 JLM builds,
  instruction purity and read-only guardrails passed. In an isolated
  FreeDOS 1.4 / Jemm 5.86 guest without an M7101 controller,
  `PWRCTL BATTERY` reported the expected no-device response both with just
  `PMU.JLM` loaded and after switching to only `FERRIC.JLM`. Both load /
  unload paths worked, before and after consolidation.
- {open} No DynaBook qualification in this slice. Audio, SD, USB, Ethernet,
  CardBus and C4.12 are outside scope.
