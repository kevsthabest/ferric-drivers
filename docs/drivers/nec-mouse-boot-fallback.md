# Option 6: cold boot with an optional USB mouse

With the DynaBook NEC mouse-only build, `NECXWR.COM /M` first checks the
bound primary OHCI root hub before requesting SMM release, changing PCI
COMMAND, resetting OHCI or publishing DMA. It uses two read-only samples.
This is an attachment check, not USB class enumeration. A connected hub or
non-mouse device can still lead to a retained start refusal.

| DOS result | Option 6 action |
| --- | --- |
| `status=0` | Continue with the USB mouse. Do not load CuteMouse. |
| `status=4 reason=43` | No attachment on the primary root hub. Load the PS/2 touchpad and continue. |
| `status=4 reason=44` | Attachment not established (for example, an unpowered or changing port). Warn, load the PS/2 touchpad and continue. |
| `status=7` (including `reason=16`) | Stop; cold power off before any retry. Do not enter the CardBus leg. |

Use the same Option 6 entry, the same single PREPFRES broker, and the same
post-mouse boot chain. Replace any rule that sends a retained `7/16` to the
touchpad. If matching the log, truncate it on invocation, test ERRORLEVEL
before FIND, and match the **status and reason together**. Missing files,
unrecognized output and other driver errors are not evidence of absence.
Keep Option 1 and the default menu entry unchanged. This does not introduce
in-session hotplug, change storage modes, or alter the CardBus fingerprint.

For hardware acceptance, stage a hash-verified matched JLM/COM pair in a
separate test directory. With the same firmware settings, make one cold
boot with no USB device attached and one with the known mouse connected
directly. Check each boot's INT 33h owner, CardBus start and DHCP. In the
empty case, a read-only PCI capture should still show 00:0C.0 COMMAND=0006.
Do not retry on a retained result, or re-enable bus mastering to force a
match. Concurrent gameplay/network load is a separate check.
