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
