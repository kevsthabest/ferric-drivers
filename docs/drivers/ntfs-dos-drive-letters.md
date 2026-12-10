# Read-only NTFS drive letter (review candidate)

`NTFSRED.JLM` is an opt-in variant of the standalone NTFSUSB reader.
`NREDIR.COM` builds from the same DOS integration source as XREDIR,
but binds only to the new read-only NTFS service. XREDIR and integrated
exFAT keep their existing behavior. NTFSRED and NTFSUSB share the FD03
resident ID and must not be loaded together.

After guarded NECBLK activation in a separate reviewed boot, the candidate
syntax is `NREDIR E: 1` (free letter and actual MBR/GPT data-partition slot).
There is no automatic selection, fallback, or boot menu change. The install
refuses before altering the CDS if the letter is occupied, the module
is wrong, the NTFS partition does not mount, or the kernel does not
report FreeDOS build 2046 with true DOS version 7.10 (FAT32 build).
The fixed FreeDOS SDA/SFT/CDS layouts also require those structures to be
in conventional DOS memory; the emulator pins and verifies the kernel image.

The letter is for normal read-only DOS operations: directory enumeration,
directory changes, opens, reads and copy-out on representable 8.3 names.
This first revision does not provide LFN/alias generation, timestamp
conversion or files larger than the DOS 32-bit size field. It does not
link create, truncate, delete, rename, metadata writes, or raw block writes.
Only one letter is mounted per boot. Do not hot-plug media; power-off is
the exit. The NTFS module refuses to unload once bound, and the existing
USB transport and baseline profiles are not changed by this source work.

The qualification fixture specifies the fourth NTFS slot on both MBR and
GPT, refuses the absent second slot, and checks the letter via FreeDOS
DIR, TYPE, and COPY to a floppy. It tests denial of create and a write-mode
open and confirms the entire USB image is unchanged. The emulator variant
uses Apple OHCI; the candidate cannot be called DynaBook-verified until
an isolated hardware test passes.
