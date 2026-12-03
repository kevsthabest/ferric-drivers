# Ethernet — Intel 82550 packet driver

A packet driver for the **Intel 82550** Fast Ethernet controller
(`8086:1229`), resident in the core JLM (`crates/gate1-svc/src/lib.rs`,
the packet-driver section) rather than a module of its own. DOS
network stacks talk to it through the classic Crynwr packet-driver
interface at `INT 60h`, exactly as they would to a conventional
packet driver — mTCP's DHCP, PING, and FTPSRV were the acceptance
workload on real hardware.

## Scope

- **Intel 82550 only.** No other Ethernet chip is supported; the
  register programming is 8255x-specific throughout.
- The driver is one backend of the core's shared packet-driver
  facade (see [core.md](core.md)); the Wi-Fi backend can take over
  `INT 60h` at runtime (verb `0x000E`) and hand it back.

## Provenance

Spec-derived, not a port: the driver was written from Intel's
**8255x Open Source Software Developer's Manual** (the SDM's
interrupt discipline — read SCB Stat/Ack, ignore the interrupt if
it isn't ours, acknowledge at the device, chain always — is the
design's law). See `NOTICES.md`.

## Verbs and clients

- `0x0003` — packet-driver probe/info
- `0x0005` — copy the real-mode packet stub into the caller's buffer
- `0x0006` — bring the NIC up on the caller's DMA block
- `0x0007` — record the incumbent `INT 60h` vector for clean detach

Clients (in `crates/cbprobe`): **NETINIT.COM** installs the driver
at boot; **NTEST.COM** is the diagnostic client (link state, MAC,
IRQ count, ARP probe).

## Evidence

Gate 2.3 passed on the DynaBook on 2026-11-21: link up on IRQ 11,
live mTCP DHCP lease and FTPSRV transfers. See
[`docs/hardware/dynabook-ss2000m-eth.txt`](../hardware/dynabook-ss2000m-eth.txt)
(MAC redacted) and the
[support-matrix excerpt](../hardware/SUPPORT-MATRIX-EXCERPT.md).

## Standalone Intel 8255x provider (opt-in)

`I8255X.JLM` (DDB FD08) is a separate Jemm loadable packet driver. It
requires `FRES.JLM` ABI 1.0, not `FERRIC.JLM`. This narrow port from Stage I
adds the standalone provider without replacing the integrated Ethernet
implementation or any boot profile. Allowed PCI IDs are `8086:1229` and
`8086:1209`, bus 0/function 0, with a firmware-assigned, aligned 64-byte
I/O BAR and usable IRQ. No other NICs are claimed.

```sh
sh scripts/build-ethernet.sh
```

The standalone outputs are `FRES.JLM`, `I8255X.JLM`, `ETHINIT.COM`,
and `NTEST.COM`. Copy all four from the same build. Use a clean FreeDOS /
Jemm 5.87 prompt in a separate profile with neither `FERRIC.JLM` nor
another packet driver:

```bat
JLOAD FRES.JLM
JLOAD I8255X.JLM
ETHINIT
```

Status 0 means initialized, 1 no usable NIC, 2 allocation failure,
3 initialization failed before DMA had to be retained, 4 busy or INT 60h
already advertises a packet driver, 5 DMA quarantined (reboot before
retry), and 9 module unavailable. DOS packet clients use INT 60h. Exit
those clients before unloading in reverse order. The module refuses
unload if clients are still active or quiescing hardware is uncertain.
DOS blocks are deliberately retained until reboot after a successful
installation: this protects clients that might have cached the stub.
Do not use repeated load/unload as an operational profile.

### Isolated QEMU verification

Use the stock FreeDOS 1.4 Floppy Edition `144m/x86BOOT.img` and the
pinned Jemm 5.87 archive from the Dockerfile. The guest uses a restricted
virtual network and sends ARP only to its virtual gateway.

```sh
python3 -B scripts/test-ethernet-qemu.py \
  --boot-floppy /path/to/144m/x86BOOT.img --jemm-zip /path/to/JemmB_v587.zip
```

For additional checks, build `sh crates/gate1-svc/build.sh` and
`sh scripts/build-cardbus.sh` and add `--integrated --cardbus`. These
check both integrated/standalone refusal orders and one FRES broker
serving both Ethernet and the CardBus provider. QEMU has no ToPIC
bridge; it does not qualify active Ethernet/CardBus overlap on a
physical system. `NTEST.COM` targets QEMU's gateway, not the DynaBook LAN.

Real DHCP, sustained checksummed transfers, DPMI, shared hardware IRQ
behavior, and physical shutdown remain separate acceptance checks.
