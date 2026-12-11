# DynaBook native VESA game acceptance

The [physical VBECTL result](https://github.com/kevsthabest/ferric-drivers/pull/102#issuecomment-7591711700) verified 16-bit RGB565 linear readback, non-aliasing banked writes, and text-mode restore. Do not repeat the diagnostic just to accept the game. This check is for native BIOS VBE under gameplay; it does not exercise VBE.JLM or a standalone sound backend.

## Fixture verified in FreeDOS/QEMU

Use the original [Interplay DOS demo of Earth 2140](https://www.dosgamesarchive.com/file/earth-2140/earth), not a Windows/HD edition. Archive reviewed: `earth.zip`, SHA-256 `f0d1b284552ee08c3a49b1c959baf741e83bdcfdeee8fe878725af9983b709ce`. The archive is not redistributed here. Extract it intact to a fresh game scratch directory, preserving subdirectories. In that scratch copy of `GAME.INI`, set `copyLevels = 1` to read the included LEVEL.WD locally rather than defaulting to the absent CD; keep the sound device set to 0 for this display test. The game needs an INT 33h mouse driver. Use one only: QEMU used CuteMouse with its virtual PS/2 mouse; on the DynaBook use the known-working mouse path for that boot. Do not stack CuteMouse on the standalone USB mouse handler.

Use the included `EARTH640.BAT`; the archive's batch invokes `EARTH.EXE x640`. The original [game manual](https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/253860/manuals/Manual%20E2140%20Eng.pdf#page=12) specifies 640×480 and 65,536 colours for that batch. FreeDOS 1.4 with QEMU standard VGA reached the intro at that resolution; the QEMU VBE trace recorded X=640, Y=480, BPP=16 and bank changes. That's launch and depth evidence in emulation, not physical gameplay evidence.

## One attended hardware run

1. Boot the existing independent Option 2 bench without FERRIC.JLM or a VESA BIOS replacement. Do not change the menu or default. Use the one mouse driver appropriate to the boot. Keep audio disabled so it can't confuse the display result.
2. In the scratch game directory run `EARTH640.BAT`. Start a tutorial or regular demo mission, scroll the map, select units and play for about two minutes. Check for wrong colours, garbled redraw, freezes and broken screen changes. Exit to readable DOS, then relaunch once. If the game fails before making a mode request, record the blocker, not a display failure.
3. Record the game/version, launch command, observed result and return/relaunch. Where the active mode can be confirmed, record it; a confirmed 8-bit or RGB555 fallback does not establish RGB565 gameplay. Quote the physical readback and this game session separately. An optional 800×600 leg is not required to close the first game check.

No boot changes, driver changes, dispatch, hardware staging, or physical gameplay are part of this documentation change.
