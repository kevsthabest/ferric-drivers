# No-core Ferric profile migration

Keep the user's working DOS profile unchanged. The goal is a clean
boot profile that does not load `FERRIC.JLM`, not another bundled
module that every driver must load. Use the resource broker only for
providers that need shared ownership and keep public DOS interfaces
stable for existing clients.

- **Resource ownership:** FRES coordinates cooperating modules. It is
  not a substitute for controller quiescence or for checking unrelated
  resident DOS software.
- **Ethernet first:** test FD07 + FD08 with real-mode clients and no core.
  Port the four standalone build outputs into a disposable FerricDOS
  image only after branch review. Keep this separate from the DynaBook's
  current profile and from C4.12.
- **Audio and CardBus next:** qualify each on its own before one
  hardware profile combines networking and audio on IRQ 11. CardBus
  provider load/unload does not establish that ATH5K or the physical
  bridge works. The standalone audio setup does not own playback.
- **USB, filesystems and mouse:** keep OHCI/EHCI companion ownership
  together initially; specify a stable block provider for exFAT/NTFS
  and a shared mouse interface before depending on them without the core.
- **PMU and built-in SD:** reuse existing standalone modules. Treat a
  real, reproducible SD sector read and shutdown as separate from
  controller detection. Do not remove any working fallbacks before the
  replacement paths meet their hardware gates.

Every candidate should record source revision, build inputs and artifact
hashes, exact module load order, and what passed in QEMU versus on silicon.
