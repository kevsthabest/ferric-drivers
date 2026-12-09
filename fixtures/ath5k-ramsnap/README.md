# RAMSNAP: DOS snapshot rehearsal

This .COM snapshots a 64-byte buffer it owns three times, then writes one
200-byte binary record to standard output. It cannot select a memory
address, read physical RAM, contact AGENTD, touch PCI/CardBus, or start DMA.
A CPU write generates the synthetic change. The other .COM variants are
controls, not different modes of a live probe.

## Build and verify offline

From this directory with NASM, Python 3 and Unicorn 2.1.4:

```sh
nasm -f bin -o RAMSNAP.COM ramsnap.asm
python3 -m unittest -v test_ramsnap.py
```

Use `-DSNAP_CASE=1` for a synthetic tag already visible at the first
post-marker sample, `2` for unchanged data, or `3` for a partial change.
The default case changes only between the first and later snapshots.
All four binaries run in a 16-bit Unicorn harness that models the DOS
program segment and stdout/exit calls. No hardware or DOS installation
is needed for the tests.

In a disposable DOS VM, redirect binary output: `RAMSNAP > SNAP.BIN`.
This is a shell redirection, not a program argument; use a new scratch
filename. Exit 0 means the complete record was written; 2 means invalid
arguments; 3 means the write failed or was short. Discard output on any
nonzero exit. Off the guest, run `python3 decode_ramsnap.py SNAP.BIN` to
compare the bytes against the declared synthetic control.

## What the bytes can and cannot show

The 8-byte header is `RSN1`, case ID, snapshot count (3) and the
little-endian width (64). It is followed by the baseline, first and
later snapshots, in that order. They are sequential byte copies, not
atomic samples or a clock. The four controls check capture and
interpretation; they say nothing about real write visibility.

A future separately reviewed fixture would take the same bounded
snapshots *inside* the test that owns the reserved DMA destination.
A first snapshot showing old data followed by the tagged write can
reject the candidate only when that write's provenance, acceptance
and order are independently established and the reads are coherent.
Seeing the tag in the first snapshot cannot prove it was visible when
the register read completed. This rehearsal never returns a DMA pass,
and it is not a live order or a change to the existing drivers.
