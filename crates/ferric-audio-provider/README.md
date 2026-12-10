# ALi M5451 read-only DOS preflight

This separate Jemm device (ALIAUD.JLM, provisional FD0D) and its real-mode
client (ALIINFO.COM) use the standalone IRQ route planner without
depending on FERRIC.JLM. No activated mode is compiled. The device only
reads PCI bus 0 and the BIOS F-segment; it restores the PCI config selector
and performs no config-data, codec, IRQ/PIC, or DMA writes. It refuses
installation next to the old FD01 core and refuses inventory if FD01
appears later. The existing VSBHDA drivers are unchanged.

- AX=0000: preview ABI AX=0100, BX=FD0D, DX=414C, carry clear.
- AX=0001: read-only inventory, same ID/marker and carry clear.
  AX=0 only means an IRQ11 route plan is available; 1 means no bus-0 M5451;
  2 means ambiguous or unsupported configuration; 3 means FD01 is present.
- AX=0002: read-only provider grade. AX=1 means inventory-only, BX=0
  advertises no setup/playback capability, CX=0 means no lease ticket,
  DX=414C with carry clear. No chip access occurs for this query.
- Unsupported verbs (including legacy prepare 002B and status 0022):
  carry set, AX=4, no client register changes beyond the reply fields, and no
  output record published.
- DOS ALIINFO checks the ABI and probes; /G verifies the grade. /P and /S make
  the negative prepare/status calls. Status 8 denotes a malformed client
  request or incompatible reply; 9 denotes absent FD0D.

Build with sh crates/ferric-audio-provider/build.sh in the pinned build
environment. To exercise the real client in FreeDOS, supply a scratch Jemm
boot image and integrated build:

    python3 crates/ferric-audio-provider/qemu-smoke.py /tmp/freedos-jemm.img out/FERRIC.JLM

The smoke uses a disposable boot image copy and emulates no ALi audio. It
checks absence, loading, both unsupported legacy verbs, unloading and
coexistence refusal. It does not establish a positive firmware/ALi match,
codec setup or VSBHDA use against this preview.

## Separate source-review setup candidate

The default ALIAUD/ALIINFO binaries and VSBHDA driver are unchanged.
The separate build-review-setup.sh target emits ALIASET.JLM and
ALISCHK.COM; do not install it or add it to an existing boot profile.

The opt-in AX=0003 (CX=5345 marker) invokes the native binding for the
offline codec recipe. ALISCHK /N invokes that exact request; /G is a
read-only grade check. Setup accepts only the Toshiba 1179:0004 revision
01 ALi M5451 at 00:06.0, a uniquely matched M1533 and a verified BIOS PIRQ
plan whose existing router nibble already encodes IRQ11. It requires
an already assigned I/O BAR with decode on, PCI D0, bus mastering off,
an already level-triggered and masked IRQ11, and no voice interrupt
enable. It claims both PCI functions, the 256-byte I/O range and IRQ11
through pinned FRES FD07, re-reads, then applies only checked codec and
reset writes. No BAR, PCI command, IRQ router, PIC or DMA programming
is implemented. Setup and grade revalidation run on the private JLM stack.

The delay source assumes the conventional DOS PIT0 18.2 Hz configuration
(reload zero, i.e. 65,536, in mode 2 or 3). Do not use it with a timer TSR
or a different reload. A bounded 5 ms delay must succeed before any claims
or codec writes; this checks the delay path, not the programmed reload.
A later delay failure after reset starts still retains resources, and does
not prove that reset was released. PIT0 is only latched, never reprogrammed.

Reply codes: 0 codec-only (not usable by VSBHDA), 1 no target M5451,
2 unsupported or changed configuration, 3 integrated FD01 present,
4 broker unavailable or claim refused, 7 setup/rollback ambiguous or
already retained. Grade 2 means codec-only with matching PCI/IRQ observation; 3 means
incomplete/held. A later mismatch permanently downgrades the grade.
No grade advertises a playback lease. Once the recipe might have
written anything, both success and failure retain ownership and block
unload for the rest of that boot.

The archived DynaBook BIOS-disabled baseline (BAR=1, command=0, IRQ=255)
cannot pass this candidate. No IRQ enable, routing guess or physical
qualification is implied. The FreeDOS/QEMU smoke uses real Jemm and
the pinned FRES binary, but no supported ALi model; only the refusal
side is exercised natively. The successful codec trace and claim/retention
order are proved by scripted host tests, not chip measurements.

Run the optional QEMU refusal smoke on a scratch boot image:

    python3 crates/ferric-audio-provider/qemu-smoke.py /tmp/freedos-jemm.img out/FERRIC.JLM \
        --review-fres /tmp/FRES.JLM

### Cold model through Jemm (not a hardware build)

`build-rehearsal.sh` produces `ALISIM.JLM` and `ALISIMT.COM` for the
offline DOS lane. The JLM runs the resource transaction on synthetic
memory, without reading or writing PCI, PIC, codec or DMA hardware.
Neither the normal inventory ABI nor the codec setup verb is exposed.
The result contains no credential, address, claim or permission for a
sound driver to use the device. Both ALIAUD and ALIASET reject the
rehearsal-only consumer protocol.

Native playback still needs same-boot proof for the actual unassigned PCI
resources and a separate playback provider. The pinned VSBHDA calls the
external driver's detect function before installing the physical IRQ
handler. Its normal start callback has no success return, and stop/close
cannot veto interrupt teardown on uncertain DMA shutdown. The standalone
adapter must wait for that handler and a verified DMA pin before permitting
launch, and must preserve ownership and the handler after an uncertain
stop. The rehearsal module does not change that order or pretend the
legacy callbacks can enforce this contract.
