# Offline Gate D BAR cache evidence

`scripts/check_gate_d_mmio.py` checks a saved capture for the two
SREV-page mappings named in the [ordering investigation](cardbus-dma-read-witness.md).
It cannot collect evidence, execute DOS commands, authorize a run, or
validate DMA shutdown. In particular, effective UC (uncacheable) on the
CPU is not proof of a live CardBus transaction or host memory visibility.

Run it on a saved JSON record:

~~~sh
python3 scripts/check_gate_d_mmio.py capture.json
~~~

Exit 0, `cache-evidence-only`, means the record describes a supported
uncached mapping of the exact SREV frame on both paths. Exit 1,
`refused`, means invalid, incomplete, unsupported, or nonqualifying
evidence. Never substitute default register values for missing captures.

## Saved evidence contract

Record the actual slot-zero DOS session. Source provenance, scope and
cleanup still belong to a reviewed coordinator order; the decoder does
not authenticate the record or tie measurements to a hardware run. It
takes **no live measurements**. There is no collector in this change.

| JSON field | Required evidence |
| --- | --- |
| `schema` | Integer 1. |
| `cpu_vendor`, `cpu_signature`, `cpuid_edx` | CPUID vendor, and leaf 1 EAX and EDX. Scope: GenuineIntel, SS 2000M's documented `06B1`, with MSR, MTRR, PAT and PSE36. |
| `vmm_version` | The pinned Jemm VMM version `0x00570005`. |
| `cr0`, `cr4` | Same-session control register values (normal cache mode, 32-bit non-PAE paging). |
| `pat`, `mtrrcap`, `mtrr_def_type` | Raw IA32_PAT, IA32_MTRRCAP and IA32_MTRR_DEF_TYPE values. |
| `variable_mtrrs` | Ordered list of objects with raw `base` and `mask` values for every variable register pair reported by MTRRCAP, including disabled pairs. The known BAR is above 1 MiB, outside fixed ranges. |
| `mappings` | Exactly two objects, `resident` and `single_page`, each with the raw `pde` and `pte` for its SREV access; both must be present 4-KiB mappings to `0xF7D04000`. |

Except for schema and CPU vendor, scalar fields are hex strings with
`0x` and exactly eight digits for 32-bit words or sixteen for 64-bit
words. MTRR pair fields are 64-bit; PDE/PTE fields are 32-bit.

Per the [Intel system programming manual, §10.5.2.2 and §10.11.4](https://www.intel.com/content/dam/support/us/en/documents/processors/pentium4/sb/25366821.pdf#page=462),
the decoder resolves matching variable ranges (or the default) and
selects the actual PAT entry from the page flags. It supports only the
UC/UC− PAT entries and UC/WB physical MTRR combinations that resolve to
effective UC, using the low four PAT slots of the observed mapping.
The decoder still validates the encodings in all eight PAT slots.
It refuses a selected WC entry even when the physical type is UC or WB.
It also refuses a physical WC range with either PAT UC− (effective WC)
or PAT UC (effective UC, but outside this decoder's scope).
An undefined overlap or an incomplete dump cannot produce a pass.

The tests use synthetic CPU-register values; only the example PTEs
come from the historical mapping report. That report did not include
the complete CPU cache state and is refused as evidence by itself.
A future collection design should preserve the effective mapping and
CPU state throughout the witness interval; this offline check cannot
rule out unsampled aliases, stale translations, or changes after the
sample. Do not modify page tables, BIOS settings, PAT or MTRRs to make
a record pass.

A separately reviewed read-only collector or sufficiently complete
existing capture is the next input. No hardware order, qualification
flag, profile or driver runtime change is included here.

The separate [diagnostic collector candidate](gate-d-capture.md)
describes how to obtain a new record. The decoder remains offline.
