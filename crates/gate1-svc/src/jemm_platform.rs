//! Integrated Jemm platform glue: uncached MMIO, bounded PIT delay, and VDMAD.
//! These are the existing resident primitives, not USB or CardBus policy.
//! Controller code still owns every PCI, reset, and port-routing decision.

#[cfg(target_arch = "x86")]
use crate::{inb, outb};

#[cfg(target_arch = "x86")]
unsafe extern "C" {
    /// Ring-0 MMIO mapper in `jlm_stub.asm` (`VMM` `_PageReserve(PR_SYSTEM)` +
    /// `_PageCommitPhys(..., PC_WRITEABLE | PC_CACHEDIS | PC_INCR)`).
    /// Returns mapped flat linear address or 0 on failure.
    fn jlm_map_mmio(phys: u32, npages: u32) -> u32;
}

#[cfg(not(target_arch = "x86"))]
unsafe fn jlm_map_mmio(_phys: u32, _npages: u32) -> u32 {
    0
}

/// Shared Ring-0 uncached MMIO mapper wrapper for crate-internal drivers.
pub(crate) unsafe fn map_mmio(phys: u32, npages: u32) -> u32 {
    unsafe { jlm_map_mmio(phys, npages) }
}

/// Busy-wait `ms` milliseconds using the hardware PIT Channel 0 counter latch.
/// Safe in Ring 0 with `IF=0` (where BIOS tick `0040:006C` does not advance)
/// and bounded by an iteration cap so a stuck timer can never hang the machine.
#[cfg(target_arch = "x86")]
pub(crate) fn delay_ms(ms: u32) {
    unsafe fn pit0_read() -> u16 {
        unsafe {
            outb(0x43, 0x00); // latch Channel 0 count without altering mode/reload
            let lo = inb(0x40) as u16;
            let hi = inb(0x40) as u16;
            lo | (hi << 8)
        }
    }
    // PIT runs at 1,193,182 Hz (Mode 3 square-wave decrements by 2 per tick ->
    // ~2,386 counts/ms; Mode 2 rate-generator -> ~1,193 counts/ms).
    let target = ms.saturating_mul(2386);
    let max_iters = ms.saturating_mul(200_000).max(200_000);
    let mut prev = unsafe { pit0_read() };
    let mut elapsed: u32 = 0;
    let mut iters: u32 = 0;
    while elapsed < target && iters < max_iters {
        let cur = unsafe { pit0_read() };
        elapsed = elapsed.saturating_add(prev.wrapping_sub(cur) as u32);
        prev = cur;
        iters += 1;
    }
}

#[cfg(not(target_arch = "x86"))]
pub(crate) fn delay_ms(_ms: u32) {}

/// Jemm `VDMAD_Lock_DMA_Region` (`INT 20h`, service 1, device 4): walks
/// Jemm's page tables for the region, verifies physical contiguity and,
/// with `DL=1`, that the region does not cross a 64 KiB physical
/// boundary. Returns the physical base in `EDX` with `CF` clear on
/// success; `CF` set on failure.
///
/// Register contract (JLM.INC / VDMAD.ASM): `ESI` = linear address,
/// `ECX` = size in bytes, `DL` = flags; `EAX`/`ECX`/`EDX` are
/// caller-saved, `EBX`/`ESI`/`EDI`/`EBP` are preserved by the service.
/// The two `.word` operands after `int 0x20` are the VxDCall inline
/// service/device pair; the handler resumes execution after them, so
/// the `setc` reads the service's own carry result.
#[cfg(target_arch = "x86")]
pub(crate) unsafe fn vdmad_lock_dma_region(lin: u32, len: u32) -> Option<u32> {
    let phys: u32;
    let failed: u32;
    unsafe {
        // Rust forbids explicit `in("esi")` on x86, while `out(reg)` CAN still
        // be allocated to ESI (which caused `pop esi` to clobber `phys`!).
        // Pin every operand to explicit non-ESI registers (EAX/ECX/EDX) so
        // `push esi` / `pop esi` can never alias any input or output.
        core::arch::asm!(
            "push esi",
            "mov esi, eax",
            "int 0x20",
            ".word 1", // VDMAD_Lock_DMA_Region
            ".word 4", // device: VDMAD
            "sbb eax, eax",
            "pop esi",
            inlateout("eax") lin => failed,
            inlateout("ecx") len => _,
            inlateout("edx") 1u32 => phys,
        );
    }
    if failed == 0 { Some(phys) } else { None }
}

/// Host builds (unit tests) have no Jemm underneath; the platform flag is
/// never set there, so this body is unreachable in practice.
#[cfg(not(target_arch = "x86"))]
pub(crate) unsafe fn vdmad_lock_dma_region(_lin: u32, _len: u32) -> Option<u32> {
    None
}

/// Jemm `VDMAD_Lock_DMA_Region` with `DL=0` (verify physical contiguity
/// without the legacy 64 KiB ISA DMA boundary restriction). Suitable for
/// 32-bit PCI bus-master NICs such as Atheros AR2413.
#[cfg(target_arch = "x86")]
pub(crate) unsafe fn vdmad_lock_dma_region_pci(lin: u32, len: u32) -> Option<u32> {
    let phys: u32;
    let failed: u32;
    unsafe {
        core::arch::asm!(
            "push esi",
            "mov esi, eax",
            "int 0x20",
            ".word 1", // VDMAD_Lock_DMA_Region
            ".word 4", // device: VDMAD
            "sbb eax, eax",
            "pop esi",
            inlateout("eax") lin => failed,
            inlateout("ecx") len => _,
            inlateout("edx") 0u32 => phys,
        );
    }
    if failed == 0 { Some(phys) } else { None }
}

#[cfg(not(target_arch = "x86"))]
pub(crate) unsafe fn vdmad_lock_dma_region_pci(_lin: u32, _len: u32) -> Option<u32> {
    None
}

/// Jemm `VDMAD_Unlock_DMA_Region` (`INT 20h`, service 2, device 4).
/// Jemm's implementation only re-checks the region; there is no pin to
/// release, but the paired call keeps the lock/unlock contract explicit
/// for hosts whose VDMAD does pin.
#[cfg(target_arch = "x86")]
pub(crate) unsafe fn vdmad_unlock_dma_region(lin: u32, len: u32) {
    unsafe {
        core::arch::asm!(
            "push esi",
            "mov esi, eax",
            "int 0x20",
            ".word 2", // VDMAD_Unlock_DMA_Region
            ".word 4", // device: VDMAD
            "pop esi",
            inlateout("eax") lin => _,
            inlateout("ecx") len => _,
            inlateout("edx") 1u32 => _,
        );
    }
}

#[cfg(not(target_arch = "x86"))]
pub(crate) unsafe fn vdmad_unlock_dma_region(_lin: u32, _len: u32) {}
