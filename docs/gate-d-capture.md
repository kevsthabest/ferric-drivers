# Gate D diagnostic collector candidate

Status: source-only, pending independent review and a separately scoped
coordinator order. No part of this candidate enables or qualifies DMA.

The ordinary ATH5K.JLM and MAPLOCAL.COM don't gain a capture command.
CI builds an alternate ATH5K.JLM and GATEDMM.COM in an isolated
`gate-d-capture-<commit>` artifact. Don't install the alternate on
normal boot media or substitute it into an existing test order. The
diagnostic build verifies that the normal stub code and data sections
still match the pre-collector baseline; intentional baseline changes
need a separately reviewed pin update.

The alternate command checks CPUID availability, name, signature and
feature bits before sampling live CR0, CR4 and a fixed MSR allowlist.
It refuses an unsupported paging mode, Jemm version or variable-MTRR
count. The latter is limited to eight pairs on this board; the decoder
still retains every observed pair, including disabled ones. The
collector reuses the existing slot-zero C4.12 MAPLOCAL path in the
*same call* so it samples both owned SREV-page PDE/PTEs before each
temporary mapping is released, not retrospectively after MAPLOCAL.
The [pinned Jemm source](https://github.com/Baron-von-Riedesel/Jemm/blob/89cd461f539120cbb4c37f677987e64823930cc7/Include/JSYSTEM.INC)
defines the `F8001000h` page-directory alias used for the PDE. The same
version's JLoad maps PTEs at `FF800000h`. Before touching the alias,
the collector checks its PTE is present and points to the current CR3
frame, both before localization and at each PDE read. This still relies
on the pinned Jemm PTE aperture, not on an independent page-table walk.
No DOS caller can choose a
register, PCI target, or page-table address.

The collector issues no device writes or control-register/MSR writes.
The existing localization code creates and releases temporary Jemm
mappings and uses the PCI address latch for scoped reads. A successful
record requires successful cleanup and fresh SREV `0x78` on both paths.
If Jemm can't free a mapping, status 7 stays visible and the coordinator
must retain its recovery interlock. No capture is printed on refusal.
This is not a guarantee against a CPU fault or a hang: a first run
requires a pinned artifact, preflight, restoration checks and a
reviewed stop/recovery plan, with no automatic retry.

Preserve the original successful GATEDMM stdout and DOS exit code in
the reviewed profile-8 session. The line is one versioned 204-byte raw
record encoded in hex; decode and validate on the host:

~~~sh
python3 scripts/decode_gate_d_capture.py GATEDMM.TXT > capture.json
python3 scripts/check_gate_d_mmio.py capture.json
~~~

Accept only a successful DOS exit and a complete record. A decoder pass
supports effective UC on both sampled mappings, not proof of bridge
ordering, host write completion, or coherent visibility. Leave the
profile, BIOS settings and DMA gates unchanged.
