# DynaBook integrated game-audio boot

GAMEAUD.IMG is a separate FreeDOS BIOS floppy image for RAM boot, not an
installer, boot-menu edit, or standalone ALi driver. It uses the integrated
FERRIC.JLM and AUDPROBE Gate 4a audio path. The hardware matrix records that
path playing DOOM and Transport Tycoon Deluxe on this chassis; this new
image must still be tried on the DynaBook. QEMU checks boot and honest audio
refusal on a machine with no M5451.

Have Luna stage the image as a separate PXE/RAM boot entry, leaving Option 1
and the current TFTP default untouched. The image starts at a DOS prompt
without loading audio drivers. On the DynaBook SS 2000M only, enter
`A:\GAMEAUD` once and check for the AUDPROBE Sound Blaster Pro resident
message. For the game already on your FAT disk, select digital Sound
Blaster Pro, 220h, IRQ 5, DMA 1. Start with sound effects only; this image
doesn't include a soundfont or a game. Verify a few effects, exit to DOS,
then launch the game again without re-running GAMEAUD. If audio setup
fails or hangs, stop and restore the normal boot. Do not try to hot-unload
or load VSBHDA, ALIASET, or an additional sound driver over this session.

Source: Ferric Drivers at SOURCE.txt; FreeDOS kernel ke2046 and FreeCOM
com086; Jemm 5.87; HDPMI32i from the tagged HX build. The workflow pins
runtime archives and the image digest. See the project licenses and
upstream source repositories (FDOS/kernel, FDOS/freecom,
Baron-von-Riedesel/Jemm, and crazii/HX).
