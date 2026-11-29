# Gate C handoff — 2026-11-29

**Gate C slot-zero activation and rollback passed on the Toshiba DynaBook SS 2000M.** The operator observed status 0 from both `CBSTART` and `CBSTOP`. ATH5K initialization, scanning and DMA remain unqualified. The DMA enable gate remains closed.

## Physical results

- `CBACTIVE.TXT` shows the active ToPIC95 bridge (`1179:0617`) with socket BAR `F7E00000`, memory window `F7D00000–F7DFFFFF`, secondary bus `02`, IRQ 11 and PCI command `0002` (memory decoding only, bus mastering disabled).
- On the tested revision, a successful start requires the driver to read child ID `168C:001A` and verify memory-only command bits on both devices. The saved CBPROBE output covers the bridge functions; the child evidence comes from the driver's success path and the operator-reported status.
- `CBPOST.TXT` matches `CBPRE.TXT` byte for byte across both bridge functions. Function 1 showed a transient change at PCI offset `0x44` during activation (bytes `E1 03` to `01 00`). Its cause remains open. The original bytes were present again after stop.

Each capture downloaded from the test directory was 2,911 bytes. SHA-256 digests:

| Capture | SHA-256 |
|---|---|
| CBPRE.TXT | `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50` |
| CBACTIVE.TXT | `e33bcf217955d9c33e28d81382765849c76d43d3f9412cd962d95cb965f8ce20` |
| CBPOST.TXT | `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50` |

## Build and deployment

- Built branch `stage-i/modularization-foundation` at `03d73a61361558eb745afe110eba3a8de84eca76`, the remote head at build time, in a fresh standalone checkout.
- Built the repository Dockerfile and ran `scripts/test-drivers.sh`. All 271 host tests passed and the aggregate JLM/COM build succeeded. The integrated Ferric DOS checkout was untouched.
- Ran `scripts/test-ethernet-qemu.sh`. The first run hit a serial-log read error on the Windows bind mount. All seven scenarios passed when rerun against the same binaries with fresh logs on the container's Linux filesystem.
- Reviewed the activation path. It requires the fixed slot-zero resource proposal, the captured PCI inventory and the Linux-derived resource exclusions. The provider checks memory-only command bits on both bridge and child and rejects DMA enable requests.
- Created a separate `C:\GATEC` directory after FTP connectivity returned. Uploaded the nine binaries and three text files sequentially in binary mode. Verified every remote size and downloaded every file for byte-for-byte comparison. The boot files and installed drivers were left intact.

## Physical test procedure used for this run

Cold boot the same BIOS 1.20 machine with Jemm loaded and JLOAD available. Leave integrated FERRIC.JLM and competing hardware drivers unloaded. Insert the known AR2413 in slot 0 and leave it there. Run each command individually.

```bat
C:
CD \GATEC
CBPROBE > CBPRE.TXT
JLOAD FRES.JLM
JLOAD CARDBUS.JLM
CBSTART
```

Only after CBSTART status 0, run `CBPROBE > CBACTIVE.TXT` and inspect it with `TYPE CBACTIVE.TXT`. Expect bridge 1179:0617, socket BAR F7E00000, child window F7D00000–F7DFFFFF, secondary bus 02, child 168C:001A and IRQ 11. The low three PCI command bits on both devices must equal 2 (memory decoding only).

If the active configuration matches, run `CBSTOP`. Only after status 0:

```bat
JLOAD -u CARDBUS.JLM
JLOAD -u FRES.JLM
CBPROBE > CBPOST.TXT
```

Stop on any unexpected nonzero status, configuration change or lockup. For 5 or 6, record output and stop before Atheros testing. For 7, cleanup is retained. Record the output and safely cold reboot without forcing unload. Keep ATH5K unloaded, scanning off and DMA disabled. Return the available captures and screen statuses for comparison of the pre-test, active and restored states.

## Verified FTP readback

| File | Bytes | SHA-256 |
|---|---:|---|
| ATH5K.JLM | 23552 | `f73a6f6391ebd64b88e19487c1c4f9825fdc40f34fde9526b839445db8e72de9` |
| ATHDIAG.COM | 475 | `d62203642b33b5eeafa1860ebd2a9609cd13d11abf559f8d11c78fa416308d94` |
| ATHSTOP.COM | 106 | `0582307afb7ff72fa96e5c575a52add6fbf1d626b3209098ace4ccb36f129c95` |
| BUILD.TXT | 543 | `aacc268c2c5a1e936419b4fe5ad0f93890a13681db23ad77c65b9cf668bc957a` |
| CARDBUS.JLM | 18432 | `2f9e12396ed5147f600082a15e6beec08467c0379aaea74f4e7ed438263d747f` |
| CBPROBE.COM | 1177 | `cb91e1811fb4668896bb3998592cf44f0d9a7fc75185f239396bc7f508510997` |
| CBSTART.COM | 108 | `4aa252ec8da06cd3811b62a49ea126ca666b7ea05517c4448fafd05118f15c85` |
| CBSTOP.COM | 107 | `f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8` |
| FRES.JLM | 5632 | `8a6f80199fb7ccc9f0bf31fbd836913635f64717d18f9cd0bde46ca0a9e8ca45` |
| PCIEVID.COM | 414 | `b3553a8dca1fc5e888e72e4305c7cd5e48ad0808bbeb6dee941bec917e0ff478` |
| README.TXT | 1127 | `7894aa2efb54885cef870ba72a832cefc3fbe141bf78049940bef1b5068ce2dd` |
| SHA256.TXT | 988 | `74191c0678621262f1d40a67ff050f3debb5bd1580bba1c052de8275348c707f` |
