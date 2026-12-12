# Standalone Intel Ethernet preview

`I8255X.JLM` plus `FRES.JLM` and `ETHINIT.COM` is the opt-in
standalone Intel 82550 (`8086:1229`) DOS packet driver from the development
branch. Its Ethernet-only build does not load `FERRIC.JLM`. The integrated
network backend and the installed boot profiles are unchanged.

Build in the pinned container:

```sh
docker build -t ferric-drivers-build .
docker run --rm -v "$PWD:/work" -w /work ferric-drivers-build \
  sh scripts/build-standalone-ethernet-preview.sh --qemu
```

Outputs are under `out/standalone-ethernet-preview/` with SHA256.TXT.
The emulator test uses a disposable FreeDOS boot and a QEMU 82550 on
a private user-mode network. It checks two installs and local packet
exchanges, removal of the packet signature, and refusal with no broker
or no NIC. Emulation does not qualify DMA teardown or hardware behavior.

The physical DynaBook Ethernet controller, its EEPROM and any installed
boot configuration were not touched. This is not an EEPROM tool or a
repair for NIC faults. Do not load it over an existing INT 60h packet
driver or mix it into Option 1. Real-hardware transfer reliability and
unload/reload remain outside this preview's evidence.

## Luna staging note — wired only, pending physical review

Hold for a reviewed private adapter and owner authorization. Pin the successful
run, head and merge commits, artifact ID and archive digest. Check SHA256.TXT
against the CI log. Only the five listed binaries belong in a new isolated
8.3 directory. Verify each remote hash. Leave both boot options, default,
installed files and EEPROM untouched. Logs and this note stay off the laptop.

Prerequisites for later review are clean FreeDOS/JemmEx NOEMS, trusted JLOAD,
no network TSR or Wi-Fi stack, no prior broker and an empty INT 60h.
Expected order is FD01CHK (resident=0), JLOAD FRES.JLM once from this set (FD0B, ABI 1.0),
JLOAD I8255X.JLM, ETHINIT (status=0). Status 4 means occupied or installed.
Stop on any failure or uncertain state. Status 5 retains DMA memory.
No retry, forced unload, automatic reboot or hot switching.
NTEST is the emulator exchange test. Physical network settings and transfer
checks need separate review. This package does not qualify audio coexistence.

ETHINIT checks for an incumbent INT 60h vector before the resident NIC
probe, then rechecks before allocation and before handoff. The initial
occupied-vector refusal does not call a resident NIC verb. The emulator
checks ownership precedence with and without an installed NIC.
