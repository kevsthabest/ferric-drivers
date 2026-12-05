# No-mastering DynaBook memory rehearsal: coordinator contract

Draft for independent review, not a hardware order. The test proves that one
independently owned page can be mapped supervisor-only and read back on the
selected boot. It does not load CardBus, ATH5K or Ferric modules, access device
IO, enable bus mastering, issue a transfer, or qualify unload/drain. Neither
the previous PCI-only qualification package nor any VM address can serve as
this test's order or page pin.

## Package and preflight

The source CI artifact is distinct from normal drivers and contains only
VCPIOWN.COM, MEMREH.JLM, MEMRUN.COM and SHA256SUMS. Verify the successful CI run,
exact reviewed head and actual build commit, artifact ID, ZIP hash and each
member's hash and size against the private order. The source artifact's own
SHA256SUMS is not the trust anchor. No VM transport client, scripts or boot
files belong in the package.

The private coordinator must verify an explicitly approved, disposable wired
DOS boot with freshly minted boot identity and pinned Jemm v5.87 loader,
profile/config, PCI baseline, and no conflicting resident or prior run. It
needs an empty isolated scratch location on verified durable disposable
media, a fixed reviewed adapter and a durable controller interlock before
the page owner is run. Stage and remotely re-hash only allowlisted files.
Never overwrite an installed component or change the boot menu for this
test. Do not dispatch from this document.

## Owner-first wire records

1. Run the exact approved VCPIOWN.COM against the coordinator's fresh lowercase
   32-hex-digit nonzero boot identity. Require DOS exit 0 and hash-verify
   collection of VCPI.RSV against the independent target digest. It is a small
   JSON record with exactly boot_id, base, and size. Verify using
   read_boot_owner in scripts/check_jemm_fixture_binding.py. The fixture
   output must not supply or replace this boot-selected frame.
2. Generate MEMREQ.BIN with make_request in scripts/memreh_evidence.py. This is
   exactly 24 bytes: ASCII MRQ1, one little-endian u32 physical base, and 16
   bytes of boot identity. Host stages it once, checks target hash, and
   confirms same live boot and no residual result file before invoking the
   pinned module/client. Do not change the frame or retry after ambiguity.
3. The coordinator invokes only the fixed module load and MEMRUN.COM with no
   arguments. The DOS client requires the exact wire length, creates MEMOBS.BIN
   exclusively before calling the resident, and only reports success after
   write, commit and close. A successful DOS return is not enough. Download
   and hash-verify the output, then call validate_result against the separately
   trusted expected boot, owner receipt digest and result digest. The 44-byte
   result is ASCII MRE1, 16 boot-identity bytes, and two triples of little-endian
   u32 linear address, PTE and translation. Require length, header, nonce,
   pinned frames, exact PTE flags and stable linear address. Empty/partial
   results, stale identity or unexpected return are a refusal/uncertain outcome,
   never a pass. Retain private evidence with digests and DOS job status.

## Recovery boundary

On verified success, mark **memory_rehearsal_pass_pending_cold_recovery**, not
cleanup verified. The frame and mappings remain until separately authorized
cold recovery. Retain the interlock, burn the deployed artifact, and record
the recovery prerequisite. For any ambiguous post-owner failure, retain the
interlock, preserve all evidence, and stop without reconnecting or issuing
further DOS jobs on transport loss. No force unload, automatic reboot, blind
retry or interlock clear. A later recovery procedure must re-establish a fresh
boot and its pinned baseline. This contract cannot authorize DMA.
