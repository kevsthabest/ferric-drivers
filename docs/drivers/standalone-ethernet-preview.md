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
