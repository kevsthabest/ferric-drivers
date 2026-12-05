//! Target-only Jemm fixed page candidate. Not linked to any JLM yet.
//! VDMAD here verifies physical translation, not ownership or page retention.
//! Ownership instead depends on the VMM fixed commit and whole-boot resident
//! lifetime. No decommit, PageFree, unlock, device I/O or engine entry point.

use core::{cell::UnsafeCell, ptr};
use crate::buffers::{self, Descriptor, Layout, PAGE_BYTES};

struct Attempted(UnsafeCell<bool>);
// Access is serialized by the unsafe resident-only entry contract.
unsafe impl Sync for Attempted {}
static ATTEMPTED: Attempted = Attempted(UnsafeCell::new(false));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    AlreadyAttempted,
    Reserve,
    Commit,
    Translation,
    Binding,
    Offset,
    Evidence(buffers::Error),
}

pub struct WritablePage {
    linear: u32,
    layout: Layout,
    bound: bool,
}

pub struct SealedPage {
    linear: u32,
    layout: Layout,
    bound: bool,
    expected_tx: [u32; 8],
    tx_len: usize,
}

fn valid_base(base: u32) -> bool {
    base != 0 && base % PAGE_BYTES as u32 == 0
        && base.checked_add(PAGE_BYTES as u32 - 1).is_some()
}

impl WritablePage {
    /// Reserve and back one fixed supervisor page for this boot, even if a later
    /// check fails. This does not access any device. Invalid input refuses before
    /// using the reservation; a failed/ambiguous reservation attempt is terminal.
    ///
    /// # Safety
    /// Call only from a trusted, non-unloadable ring-0 JLM on the reviewed Jemm
    /// build with matching VMM/VDMAD service implementations. Serialize calls
    /// outside interrupts, and establish that the lane cannot master and no
    /// engine can write the page during initialization or preparation readback.
    /// The physical pin must come from the reviewed order, not from this call.
    pub unsafe fn reserve_once(pinned_physical: u32) -> Result<Self, Error> {
        if !valid_base(pinned_physical) {
            return Err(Error::Evidence(buffers::Error::Address));
        }
        unsafe {
            let marker = ATTEMPTED.0.get();
            if ptr::read_volatile(marker) {
                return Err(Error::AlreadyAttempted);
            }
            ptr::write_volatile(marker, true);
            let linear = reserve();
            if !valid_base(linear) {
                return Err(Error::Reserve);
            }
            if !commit_fixed(linear >> 12) {
                return Err(Error::Commit);
            }
            let physical = translate(linear).ok_or(Error::Translation)?;
            let layout = Layout::new(physical, pinned_physical).map_err(Error::Evidence)?;
            Ok(Self { linear, layout, bound: false })
        }
    }

    /// Bind a page already held by the separate boot owner, not by this fixture.
    ///
    /// # Safety
    /// A trusted coordinator must independently authenticate the owner, receipt,
    /// and boot, and confirm the retained VCPI allocation is exclusively owned.
    /// Entry conditions: pinned Jemm v5.87, its normal non-PAE page-map region,
    /// ring 0, serialized outside IRQs, no bus mastering and no other writer.
    /// The frame must not be freed or remapped for the entire boot.
    pub unsafe fn bind_owned_once(physical: u32) -> Result<Self, Error> {
        if !valid_base(physical) {
            return Err(Error::Evidence(buffers::Error::Address));
        }
        unsafe {
            let marker = ATTEMPTED.0.get();
            if ptr::read_volatile(marker) {
                return Err(Error::AlreadyAttempted);
            }
            ptr::write_volatile(marker, true);
            let linear = reserve();
            if !valid_base(linear) {
                return Err(Error::Reserve);
            }
            if !bind_fixed(linear >> 12, physical >> 12) {
                return Err(Error::Commit);
            }
            // Nothing touches the mapped frame until both readbacks agree.
            if !valid_binding(linear, physical) {
                return Err(Error::Binding);
            }
            let translated = translate(linear).filter(|&addr| addr == physical)
                .ok_or(Error::Translation)?;
            let layout = Layout::new(translated, physical).map_err(Error::Evidence)?;
            Ok(Self { linear, layout, bound: true })
        }
    }

    pub fn layout(&self) -> Layout { self.layout }

    /// Byte writes are bounded to the one committed supervisor page.
    pub fn write(&mut self, offset: usize, byte: u8) -> Result<(), Error> {
        if offset >= PAGE_BYTES {
            return Err(Error::Offset);
        }
        unsafe { ptr::write_volatile((self.linear as usize + offset) as *mut u8, byte) };
        Ok(())
    }

    /// Consume write access and check live bytes as well as the translation.
    /// Failure intentionally leaves the page resident and unusable.
    pub fn seal(self, expected_tx: [u32; 8], tx_len: usize)
        -> Result<(SealedPage, [Descriptor; 2]), Error>
    {
        let page = SealedPage { linear: self.linear, layout: self.layout, bound: self.bound, expected_tx, tx_len };
        let snapshot = page.verify_before_start()?;
        Ok((page, snapshot))
    }
}

impl SealedPage {
    pub(crate) fn layout(&self) -> Layout { self.layout }

    pub(crate) fn read(&self, offset: usize) -> Option<u8> {
        if offset >= PAGE_BYTES { return None; }
        Some(unsafe { ptr::read_volatile((self.linear as usize + offset) as *const u8) })
    }

    pub(crate) fn verify_translation(&self) -> Result<(), Error> {
        if self.bound && !unsafe { valid_binding(self.linear, self.layout.bus_base()) } {
            return Err(Error::Binding);
        }
        if unsafe { translate(self.linear) } != Some(self.layout.bus_base()) {
            return Err(Error::Translation);
        }
        Ok(())
    }

    /// Call again before a separately authorized start while engines are still
    /// off. No token, master enable or transfer action is implemented here.
    pub fn verify_before_start(&self) -> Result<[Descriptor; 2], Error> {
        self.verify_translation()?;
        let snapshots = self.layout.verify(|i| self.read(i), self.expected_tx, self.tx_len)
            .map_err(Error::Evidence)?;
        self.verify_translation()?;
        Ok(snapshots)
    }
}

// Ordinals match the pinned Jemm JLM.INC / VMM.ASM implementation. VMM stack
// services are caller-cleanup; preserve the x86 callee-saved set on the Jemm side.
unsafe fn reserve() -> u32 {
    let linear: u32;
    unsafe {
        core::arch::asm!(
            "push 0",
            "push 1",
            "push 0x80080000", // PR_SYSTEM: reserve supervisor address space
            "int 0x20",
            ".word 0x27, 1",  // VMM _PageReserve
            "add esp, 12",
            lateout("eax") linear, lateout("ecx") _, lateout("edx") _,
        );
    }
    linear
}

unsafe fn commit_fixed(page: u32) -> bool {
    let result: u32;
    unsafe {
        core::arch::asm!(
            "push 0x00020088", // PC_WRITEABLE | PC_LOCKED | PC_FIXED, not PC_USER
            "push 0",           // pagerdata
            "push 3",           // PD_FIXEDZERO
            "push 1",
            "push eax",
            "int 0x20",
            ".word 0x28, 1",   // VMM _PageCommit
            "add esp, 20",
            inlateout("eax") page => result, lateout("ecx") _, lateout("edx") _,
        );
    }
    result != 0
}

unsafe fn translate(linear: u32) -> Option<u32> {
    let failed: u32;
    let physical: u32;
    unsafe {
        core::arch::asm!(
            "push esi",
            "mov esi,eax",
            "int 0x20",
            ".word 1, 4", // VDMAD_Lock_DMA_Region, a translation check in Jemm
            "sbb eax,eax",
            "pop esi",
            inlateout("eax") linear => failed,
            inlateout("ecx") PAGE_BYTES as u32 => _,
            inlateout("edx") 0u32 => physical,
        );
    }
    if failed == 0 && valid_base(physical) { Some(physical) } else { None }
}

// v5.87 _PageCommitPhys installs a PTE but does not reserve the frame.
unsafe fn bind_fixed(linear_page: u32, physical_page: u32) -> bool {
    let result: u32;
    unsafe {
        core::arch::asm!(
            "push 0x00020000", // PC_WRITEABLE only
            "push edx",
            "push 1",
            "push eax",
            "int 0x20",
            ".word 0x2a, 1", // VMM _PageCommitPhys
            "add esp, 16",
            inlateout("eax") linear_page => result,
            inlateout("edx") physical_page => _,
            lateout("ecx") _,
        );
    }
    result != 0
}

unsafe fn valid_binding(linear: u32, physical: u32) -> bool {
    // Jemm v5.87 non-PAE recursive PTE region. Preserve begin-block (0x200)
    // and require mapped (0x400), present + writable with only A/D drift.
    let pte = 0xff80_0000u32 + ((linear >> 12) << 2);
    unsafe { ptr::read_volatile(pte as *const u32) & !0x60 == (physical | 0x603) }
}
