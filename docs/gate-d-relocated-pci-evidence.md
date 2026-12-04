# Gate D: resource evidence required after PCI relocation

Status: offline analysis only. Do not change the Gate D fixture, CardBus authorization, the diagnostic's NEC control address, or DMA policy on this evidence alone. No AgentD dispatch.

## Findings

- The M1644 path in the [Linux ALi AGP driver](https://kernel.googlesource.com/pub/scm/linux/kernel/git/stable/linux-stable.git/+/a4da411e41892628f35aa180a78b7b0f8f1e3038/drivers/char/agp/ali-agp.c) uses [PCI BAR0](https://kernel.googlesource.com/pub/scm/linux/kernel/git/stable/linux-stable.git/+/a4da411e41892628f35aa180a78b7b0f8f1e3038/drivers/char/agp/agp.h) as the bus base, decodes the size from the low nibble of 0xBC (8 means 64 MiB), and uses 0xC4 for tag control. The two stable extended registers therefore do not pin the aperture base. This interpretation does not assert the AGP translation state or identify what assigned BAR0.
- On the archived layouts, the 64 MiB range at the relocated BAR0 and the relocated endpoint ranges fit within the static PCI0._CRS high window, and do not intersect the fixed CardBus allocations or archived motherboard exclusions. Endpoint pairwise checks are clear under the [previously measured sizes](https://github.com/kevsthabest/ferric-dos/blob/a9b1799bbcaba11872343c7ac194c6d58528849b/docs/hardware/dynabook-ss2000m/research/linux-resource-qualification.md). Natural-alignment upper bounds also clear the fixed CardBus ranges, but conservatively overlap for OHCI0/OHCI1 and EHCI/SD: that is not measured overlap. Do not treat a BAR base as a measured size or extrapolate the bound to a nonconforming or ambiguous BAR.
- The historical evaluated PNP0C01 list is from a Linux boot whose enumeration included OS assignments. It does not establish the live reservations for a relocated DOS boot. The [static ACPI analysis](https://github.com/kevsthabest/ferric-dos/blob/a9b1799bbcaba11872343c7ac194c6d58528849b/docs/hardware/dynabook-ss2000m/research/acpi-resources.md) shows that MEM._CRS obtains a firmware response dynamically. Static AML analysis, PCI config dumps, and E820 alone do not replace it. Do not call the firmware trigger directly or interpret an empty/failed response as proof of no reservations.

## Evidence package to review before changing code that touches hardware

1. First look for a trusted existing evaluated motherboard resource map, with provenance and a matching relocated PCI capture. Capture both before any Ferric load. Record machine/board and BIOS identity, boot/config context and whether a tool or OS reassigned resources. Static root containment and evaluated motherboard exclusions must be separate inputs. Keep raw captures private.
2. If there is no matching archive, a supported ACPI interpreter on the target is needed. Prefer an already available environment or a separately reviewed capture plan. An OS resource view is admissible only if the relocated layout and relevant state can be correlated with the DOS preflight; simply booting a different OS may change the layout. A DOS-only E820 collector can corroborate parts of the map but cannot qualify MEM._CRS. Do not introduce a custom SMI caller, boot an alternate OS, change BIOS settings, or touch the DynaBook as part of this offline slice.
3. A prospective host-only validator should fail on incomplete/wrong-boot evidence, invalid or overflowing ranges, unknown BAR encodings, changed chipset/bridge identity or routing, missing root containment, or overlap with any motherboard exclusion or occupied range. Add fixtures for the original/relocated layouts, an exclusion covering one byte of the proposed window, exact end boundaries, ambiguous sizing, and malformed or missing provenance. Keep the actual active and final comparisons against the run's own preflight.
4. A host-side pass does not override the independent pinned CardBus authorization or the ATH5K NEC positive-control check. Any later production proposal must preserve the fixed CardBus/child targets; validate the live NEC BAR and the qualified controller identity before mapping it; and use the same reviewed constraints in coordinator and provider. Cache evidence remains distinct from DMA drain proof.

Until the matching evidence exists, leave all runtime gates and the normal boot profile unchanged.

## Offline checker prototype

Run `python3 scripts/check_gate_d_resources.py REPORT.json`. Its only success
output is `consistent-only`; refusal is a nonzero exit. Run the isolated
tests with `python3 -m unittest discover -s scripts -p test_check_gate_d_resources.py -v`.

The normalized JSON schema has version `1`, a `pci` object containing
`context`, `agp_bar0`, `agp_bc` and the named `bars`, and a `firmware`
object containing `context`, `source` (exactly `evaluated-pnp0c01`),
and a nonempty list of `reserved` objects with `base` and `length`.
Addresses and lengths are integers. Each context carries the exact
platform tag `ss2000m-ds75p2-bios120`, profile `8`, a boot identifier
and a lowercase SHA-256 string for the PCI snapshot. See the tests for
synthetic examples.

Identical context metadata is a consistency check, not proof that somebody
did not copy it. The script neither reads raw captures nor authenticates
their provenance or validates unchanged bridge routing. It uses historical
endpoint sizes, the known graphics range, and fixed CardBus allocations.
It does not qualify a live boot, change a pin, or authorize mapping or
loading a driver; there is intentionally no integration into AgentD or CI.
