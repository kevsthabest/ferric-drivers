# DynaBook NEC OHCI: original startup and standalone handoff

This is a source/evidence review, not a hardware order. Leave the existing boot profiles, integrated stack, NECOBS, and NECMIX unchanged.

## What the original stack did

[Documented DOS startup](../BUILDING.md#loading-and-using-the-built-modules-on-dos) loads JemmEx (NOEMS), includes USBDRV.SYS if DOS drive letters are needed, then loads FERRIC.JLM. USBPROBE.COM invokes the resident USB init; it is not a separate controller driver. EHCPROBE/FSLOAD were a separate Stage H path for high-speed storage and companion routing; their [hardware success](../hardware/SUPPORT-MATRIX-EXCERPT.md) does not qualify current standalone primary OHCI admission. This is the documented original path, not a fresh readback of the laptop's installed CONFIG.SYS or AUTOEXEC.BAT.

The [historical integrated implementation](https://github.com/kevsthabest/ferric-drivers/blob/87d437d7a725ce0bb0d7d1973ccf40075137cb4a/crates/gate1-svc/src/ohci.rs#L1724-L1814) enabled PCI memory and bus mastering before initialisation. With HcControl.IR set it requested firmware ownership release and polled IR, but there was no fail-closed check after the poll. It proceeded to disable legacy emulation, mask controller interrupts and reset. Reuse the firmware request protocol, not its unconditional continuation after timeout. The historical code and functional USB reports do not prove that a release was acknowledged on any given boot. [OpenHCI ownership management, §5.1](https://dl.xkwy2018.com/downloads/documents/hcir1_0a.pdf#page=52) and [Linux's OHCI implementation](https://github.com/torvalds/linux/blob/master/drivers/usb/host/ohci-hcd.c) are references for a bounded acknowledged handoff, not replacements for target evidence.

## What we measured this time

- Option 7 loaded NECMIX.JLM and could not serve the NECOBS client protocol. The `0008/FFFF` reply was not controller evidence.
- A separate diagnostic boot started without Jemm, then loaded JemmEx v5.87 manually and JLOAD reported NECOBS.JLM loaded. NECOBS returned `0023/0006` and DOS returned to the prompt. PCI memory decoding and bus mastering were enabled on primary `00:0C.0`. `0023` folds HcControl.IR and HceControl.EmulationEnable into the same refusal; it does not disclose which bit was set, whether any DMA was active, or anything about companion ownership. The profile number and target binary hashes were not in the images.
- NECMIX rejects PCI command `0006` before the OHCI idle check. Permitting it by itself is not a fix.

## Narrow implementation boundary

Look for an existing read-only register dump that distinguishes routing from emulation before adding diagnostics. If none exists, extend the passive fixture to report the two cause bits separately while preserving refusal behavior and all no-write guarantees. Do not assume the ownership request applies when only legacy emulation is enabled.

For an IR-set controller, build and test a separate fail-closed handoff seam offline before considering native staging. Require exact primary function and unchanged aperture, no competing resident, one request, bounded observation of firmware acknowledgment, and a terminal refusal on timeout, unreadable state, or PCI drift. Test the never-acknowledges, legacy-emulation-only, and immediate reassertion cases; none may fall through to reset, PCI command rebinding, queue publication, or INT 33h installation. Acknowledgment alone is not DMA drain, and a sibling sharing the PCI device or IRQ is not admitted by a primary result. Preserve existing controller ownership and teardown gates until the transition into their preconditions is actually proven. Initial live work needs a separately reviewed isolated order, not a changed startup profile.

## Offline fixture

`ohci_handoff.rs` is included by the USB host crate's test runner only. It
does not link into a DOS binary and has no PCI, MMIO, IRQ, reset, DMA, or hook
backend. A mock supplies exact primary identity, topology, and both ownership
flags, and records at most one abstract release request. Two stable clear
samples are classified as acknowledgment only; neither success nor refusal
can activate USB. The 20-poll cap bounds the mock; it is not a wall-clock
guarantee for a future real backend. Run `sh scripts/run-host-tests.sh`.

## DOS preflight for the handoff

Build mode 7 produces NECFLAG.JLM and NECFLAG.COM. It uses the same checked
read-only aperture as NECOBS, with a different client marker to reject the
wrong resident. Status `0030` means neither flag, `0031` means firmware
interrupt routing only, `0032` means legacy emulation only, and `0033` means
both. These are register observations, not permission to start or claims
that the controller is idle. A changed, unreadable, or wrong device refuses.
Neither mode issues a firmware release request. A separately reviewed native
request backend and bounded timeout are still needed for a handoff attempt.
