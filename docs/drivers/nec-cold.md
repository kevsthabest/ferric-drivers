# NECCOLD — SS 2000M NEC EHCI cold activation review

This is an isolated engineering candidate. No hardware dispatch, installation,
boot change or physical write test is part of this review. Keep both installed
profiles and the default intact. A successful emulator run cannot qualify
native PCI writes or DMA on the laptop.

## Scope

The cold variant builds NECCOLD.JLM and NECCOLD.COM only with
`FERRIC_NEC_EHCI=cold sh scripts/build-ehci-emulated-prepare.sh`.
It has its own FD0C identity marker and verb 0031h. It requires one FD0B
broker, excludes FD01 and FD0E, and cannot coexist with another FD0C
owner. NECEHCI remains the separate prepare-only entry.

The matched client checks E820 for overlap and supplies a private 16 KiB
arena. The cookie distinguishes the checked client, not a security boundary.
Use only after independent review of the ALi chipset decodes and reservation
of the fixed 4 KiB pages F7EBF000, FE001000 and FE000000 for these functions.
E820, historical BAR values and a quiet PCI census alone cannot establish
that reservation. The hardware lab must independently verify this platform
condition before considering any run. The supplied review ZIP is not a boot
package or an authorization to run.

## Transaction

1. Register FD0C and acquire all three PCI functions and both MMIO claims.
   Refuse other hardware, active bus masters, assigned secondary BARs,
   ambiguous power capabilities, ROM/PCI collisions and bridge forwarding.
2. Require the primary in D0. Wake only disabled D3hot secondary functions
   via PMCSR, then check identity, command, power and occupancy again.
   Assign .1 and .2 with decode off, then enable memory decode only.
3. Confirm idle OHCI and firmware release, NEC 0.95, halted EHCI and
   explicit five-port map around the VDMAD pin. Only EHCI gets a writable
   register mapping. A clean D0 refusal before reset restores the original
   commands and BARs in reverse order. A wake or ambiguous rollback retains
   custody. No speculative return to D3 or forced teardown.
4. Before reset, interlock unload and repeat entry for the rest of the boot.
   Initialize the integrated idle queue head, HCRESET and validate the
   halted registers and queue address before enabling only EHCI mastering.
   Require RUN, ASE and asynchronous status with no controller error.
   USBINTR, periodic scheduling and CONFIGFLAG stay clear. There is no
   port takeover, device enumeration, filesystem mount or storage command.

Status 0 means running and resident. Status 1 identifies an arena failure,
2 a platform or controller refusal, 4 a resource refusal, 5 an incompatible
client or failed memory check and 9 a missing provider. Status 7 means
retained state. Both 0 and 7 keep the DOS arena resident and veto unload.
Stop on any unexpected return. Never retry or force unload a retained session.

## Evidence boundaries

Host tests exercise D0 and D3hot, command and BAR readback, reverse rollback,
conflicts, drift and the EHCI-only master transition using synthetic devices.
FreeDOS CI checks wrong-hardware refusal, missing broker, client separation,
unload, existing FD0B/VDMAD fixtures and the same idle-ring starter on
emulated EHCI. The emulator does not reproduce this NEC silicon.
