# DynaBook native VESA game acceptance

The [physical VBECTL result](https://github.com/kevsthabest/ferric-drivers/pull/102#issuecomment-7591711700) verified 16-bit RGB565 linear readback, non-aliasing banked writes, and text-mode restore. Do not repeat the diagnostic just to accept the game. This check is for native BIOS VBE under gameplay; it does not exercise VBE.JLM or a standalone sound backend.

## Fixture verified in FreeDOS/QEMU

Use the original [Interplay DOS demo of Earth 2140](https://www.dosgamesarchive.com/file/earth-2140/earth), not a Windows/HD edition. Archive reviewed: `earth.zip`, SHA-256 `f0d1b284552ee08c3a49b1c959baf741e83bdcfdeee8fe878725af9983b709ce`. The archive is not redistributed here. Extract it intact to a fresh game scratch directory, preserving subdirectories. In that scratch copy of `GAME.INI`, set `copyLevels = 1` to read the included LEVEL.WD locally rather than defaulting to the absent CD; keep the sound device set to 0 for this display test. The game needs an INT 33h mouse driver. Use one only: QEMU used CuteMouse with its virtual PS/2 mouse; on the DynaBook use the known-working mouse path for that boot. Do not stack CuteMouse on the standalone USB mouse handler.

Use the included `EARTH640.BAT`; the archive's batch invokes `EARTH.EXE x640`. The original [game manual](https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/253860/manuals/Manual%20E2140%20Eng.pdf#page=12) specifies 640×480 and 65,536 colours for that batch. FreeDOS 1.4 with QEMU standard VGA reached the intro at that resolution; the QEMU VBE trace recorded X=640, Y=480, BPP=16 and bank changes. That's launch and depth evidence in emulation, not physical gameplay evidence.

## One attended hardware run

1. Boot the existing independent Option 2 bench without FERRIC.JLM or a VESA BIOS replacement. Do not change the menu or default. Use the one mouse driver appropriate to the boot. Keep audio disabled so it can't confuse the display result.
2. In the scratch game directory run `EARTH640.BAT`. Start a tutorial or regular demo mission, scroll the map, select units and play for about two minutes. Check for wrong colours, garbled redraw, freezes and broken screen changes. Exit to readable DOS, then relaunch once. If the game fails before making a mode request, record the blocker, not a display failure.
3. Record the game/version, launch command, observed result and return/relaunch. Where the active mode can be confirmed, record it; a confirmed 8-bit or RGB555 fallback does not establish RGB565 gameplay. Quote the physical readback and this game session separately. The 800×600 depth checks below are separate from acceptance of the 640×480 game leg.

## Extended 800×600 colour-depth leg

The [DynaBook's own Trident VBIOS capture](https://github.com/kevsthabest/ferric-dos/blob/main/docs/hardware/dynabook-ss2000m-vbe.txt) lists these modes. Exercise these after the game check, record the actual reported mode, and verify readable DOS text between runs. These are diagnostics, not claims that Earth 2140 uses each format.

| Requested display | DynaBook BIOS mode | Check |
| --- | --- | --- |
| 32-bit colour (not 32 colours) | `0115h`, 800×600×32 | With HDPMI32i, run `VBECTL 800` (not `/M`, which is mapping only). Inspect the colour bars and require `0115h` / `800x600x32` in the result; a 16-bit fallback does not pass this row. |
| 64K colours | `0113h` / `0114h`, both reported as 16 bpp | Run `VBECTL 800 /S` to require RGB565, not just a 16-bpp storage slot. Inspect the bars and require the readback and text restore to pass. Use the separate existing bank test if rechecking banked access. |
| 256 colours | `0103h`, 800×600×8 indexed | After BIOS-only acceptance, use the existing qualified `VBEPAL.COM` and standalone `VBE.JLM` (ABI 1.3+) with HDPMI32i. Check the colour bands and grey ramp visually; the provider does not return palette entries for readback. If not staged, record pending rather than trying to select 8 bpp with VBECTL. |

The captured BIOS lists a separate 16-colour (4-bpp) 800×600 mode, `0102h`, but no 32-colour (5-bpp) mode. Do not treat the game, palette, linear-framebuffer and banked checks as interchangeable.

No boot changes, driver changes, dispatch, hardware staging, or physical gameplay are part of this documentation change.
