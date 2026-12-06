# FreeDOS ACPI pointer diagnostic: optional RAM-only PXE image

This image provides only the FreeDOS kernel, FreeCOM, a minimal boot
configuration, and the existing read-only RSDP diagnostic. There is no
installer, AGENTD, Jemm, network driver, CardBus/ATH5K, or DMA test. PXE is
only the delivery path; DOS itself does not start networking. It never
automatically runs the diagnostic. On the RAM floppy, `RUNRSDP` collects
`A:\RSDP.BIN` if the firmware pointer is unambiguous, refuses to replace a
prior capture, and leaves the result in RAM. It is lost on reboot; a separate
reviewed evidence-export path is needed before using this as a formal capture.
This is not a FADT collector or timer qualification. The emulated
PXELINUX/MEMDISK boot changes reported conventional memory without moving
the EBDA pointer. The unchanged collector correctly refuses that inconsistent
layout and leaves no file. Treat this package as a boot rehearsal, not a
replacement for the installed wired DOS capture profile.

Use the optional menu stanza only with a reviewed legacy BIOS PXELINUX setup,
its matched MEMDISK, and the tagged image, after validating the image SHA-256.
Do not change the existing default, installed boot files, or TFTP serving here.
Image readiness implies no DynaBook run, baseline, recovery, or interlock
approval. A disposable Windows runner rehearsal is separate; Windows is never
needed on the DynaBook.

The FreeDOS 2046 kernel and FreeCOM 0.86 are GPL-covered: the matching upstream
source archives, including their licensing terms, are included with this image.
The in-tree assembler and shell sources provide the diagnostic and image recipe.
PXELINUX and MEMDISK are supplied by the PXE server setup, not by this archive.
