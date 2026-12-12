# Standalone DynaBook display package

Verify every file in `SHA256SUMS` against the downloaded package. `SOURCE.txt`
pins the exact source commit. This package includes the default-feature
`VBE.JLM` (Jemm device FD04), plus `VBEMODE.COM`, `VBECTL.COM`, `VBEPAL.COM`
and `VBEPROBE.COM`. It does not include JemmEx, HDPMI32i or a game.

## Find and test the exact mode you want

At a clean DOS text prompt, close any graphics client first.

- `VBEMODE` lists the BIOS-supported graphics modes on this machine, without
  switching modes or requiring DPMI or VBE.JLM. Use `VBEMODE > MODES.TXT`
  to keep the entire list. Each row gives a four-digit BIOS mode ID,
  resolution, reported bits per pixel and the available BIOS access paths
  (`BANK` and/or `LFB`). For direct colour, the numbers following each
  access path are its red/green/blue component widths. For example,
  `5/5/5` means 32K colours, and `5/6/5` means 64K colours even if the
  BIOS calls both 16 bpp. Indexed 8 bpp gives 256 palette entries, and
  32 bpp generally means 24 colour bits plus padding.
- `VBEMODE hhhh L` or `VBEMODE hhhh B` requests the **exact** listed ID
  and linear or banked access respectively. It checks BIOS mode readback
  and immediately returns to DOS text mode, without touching pixels.
  It does not fall back. A refusal is not a successful graphics switch.
- For actual framebuffer checks: `VBECTL 800 /S` tests RGB565 with HDPMI32i;
  `VBECTL 800 /S /B` tests banked RGB565 before DPMI; `VBEPAL` exercises
  the standalone module's 800×600×8 palette path with HDPMI32i.
  `VBECTL 800` prefers 32 bpp but may fall back to 16; check its output,
  or use the listed 32-bpp ID with `VBEMODE` to avoid any fallback.
- For native VESA gaming, pick the supported mode from the game's own
  setup. The BIOS already supplies those modes; installing VBE.JLM does
  not add phantom resolutions or automatically change a game's mode.

## Option 6 staging

Stage the verified `VBE.JLM` as `C:\VBE\VBE.JLM` beside these tools, only
in the standalone profile. The existing guarded JLOAD can load it; leave
Option 1 untouched. Loading the module alone should not switch the video
mode. Do not leave diagnostics that switch modes in the boot sequence.

## What the list does not prove

The mode list comes from the BIOS, not a list of modes accelerated by
VBE.JLM. The driver attaches to a client's active packed linear mode
(8/15/16/24/32 bpp with a valid mapping); planar or banked-only modes
may still be usable by BIOS-native games but aren't part of that API.
Support for an advertised mode isn't proof the panel displays it cleanly
or that every colour format has hardware acceleration. The full package
still requires an attended DynaBook trial for the exact artifact. For a
native game check, see [the VESA acceptance notes](https://github.com/kevsthabest/ferric-drivers/blob/4c430d921e776371d206c61218c53922654809d6/docs/drivers/vbe-game-acceptance.md).
