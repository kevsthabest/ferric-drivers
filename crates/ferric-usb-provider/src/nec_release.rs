// SPDX-License-Identifier: GPL-2.0-only
//! Isolated, one-shot DynaBook firmware release. Never starts the controller.
use super::*;
use ferric_usb_host::ohci_nec_release::{Attempt, Binding, Io, Outcome, Refusal};

unsafe extern "C" {
    fn usbstand_ehci_reserve() -> u32;
    fn usbstand_ehci_commit(linear: u32, phys: u32) -> u32;
    fn usbstand_ehci_unmap(linear: u32) -> u32;
    fn usbstand_nec_no_competitor() -> u32;
}

// Dispatch holds IF clear and uses a private stack. Never release this latch on
// a request, successful or not. The fixture is not a pass-through to NECMIX.
struct Session(UnsafeCell<Attempt>);
unsafe impl Sync for Session {}
static SESSION: Session = Session(UnsafeCell::new(Attempt::new()));

fn bound_command(slot: Slot, command: u16) -> Option<PciSnapshot> {
    if unsafe { usbstand_nec_no_competitor() } != 1
        || ferric_usb_host::inventory::ss2000m_primary_ohci(super::super::pci_bus0) != Some(slot)
    {
        return None;
    }
    snapshot(slot).filter(|s| s.command == command && ss2000m_aperture_clear(s.bar0))
}

fn bound(slot: Slot) -> Option<PciSnapshot> { bound_command(slot, 6) }

#[cfg(feature = "ss2000m-takeover")]
struct Map(UnsafeCell<Option<u32>>);
#[cfg(feature = "ss2000m-takeover")]
unsafe impl Sync for Map {}
#[cfg(feature = "ss2000m-takeover")]
static ACK_MAP: Map = Map(UnsafeCell::new(None));

// Match the original DOS PIT clock source without changing a reload or mode.
// The isolated profile must leave channel 0 at BIOS reload 65536 (modes 2/3).
// Refuse inconsistent mode, wrap or a large gap instead of guessing elapsed time.
struct Clock {
    last: Option<(u8, u16)>,
    cycles: u32,
}
impl Clock {
    fn read(&mut self) -> Option<u64> {
        let (status, lo, hi): (u8, u8, u8);
        unsafe {
            core::arch::asm!(
                "out 0x43, al",
                "in al, 0x40",
                "mov cl, al",
                "in al, 0x40",
                "mov dl, al",
                "in al, 0x40",
                inout("al") 0xc2u8 => hi, out("cl") status, out("dl") lo,
                options(nostack, nomem),
            );
        }
        let mode = status & 0x7f;
        let count = u16::from_le_bytes([lo, hi]);
        let scale = match mode { 0x34 => 1193, 0x36 if count & 1 == 0 => 2386, _ => return None };
        if let Some((expected, before)) = self.last {
            let advance = before.wrapping_sub(count);
            if mode != expected || advance > 8192
                || (count > before && (before > 8192 || count < 57344))
            {
                return None;
            }
            self.cycles = self.cycles.checked_add(u32::from(advance))?;
        }
        self.last = Some((mode, count));
        Some(u64::from(self.cycles / scale))
    }
}

struct Native {
    slot: Slot,
    initial: PciSnapshot,
    page: u32,
    clock: Clock,
}

impl Io for Native {
    fn binding(&mut self) -> Option<Binding> {
        let s = bound(self.slot).filter(|s| *s == self.initial)?;
        Some(Binding {
            bdf: (0, self.slot.device(), self.slot.function()),
            id: s.id, class_rev: s.class_rev, bar: s.bar0, command: s.command,
            exclusive_aperture: true, // clean isolated boot + broker claim + bound()
        })
    }

    fn read32(&mut self, offset: u16) -> Option<u32> {
        if !matches!(offset, 0 | 4 | 0x10 | 0x100) { return None; }
        Some(unsafe { core::ptr::read_volatile((self.page + u32::from(offset)) as *const u32) })
    }

    fn write32(&mut self, offset: u16, value: u32) -> bool {
        if (offset, value) != (8, 8) || bound(self.slot) != Some(self.initial) { return false; }
        unsafe {
            *RETAIN.0.get() = true;
            core::ptr::write_volatile((self.page + 8) as *mut u32, 8);
        }
        true
    }

    fn monotonic_ms(&mut self) -> Option<u64> { self.clock.read() }

    fn wait_until_ms(&mut self, earliest: u64, deadline: u64) -> bool {
        for _ in 0..200_000 {
            match self.clock.read() {
                Some(t) if t < earliest => (),
                Some(t) => return t < deadline,
                None => return false,
            }
        }
        false
    }
}

fn refusal(reason: Refusal) -> u32 {
    match reason {
        Refusal::UnreadableOrChanged => 0,
        Refusal::NoFirmwareRouting => 1,
        Refusal::LegacyEnabled => 2,
        Refusal::NotificationMasked => 3,
        Refusal::Timing => 4,
        Refusal::WriteUncertain => 5,
        Refusal::OwnershipReasserted => 6,
        Refusal::NoStableAcknowledgment => 7,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn usbstand_nec_release() -> u32 {
    release(false)
}

fn release(require_root_attachment: bool) -> u32 {
    const UNKNOWN: u32 = 0xffff_0000;
    if usbstand_can_unload() == 0 { return UNKNOWN | 0x41; }
    let Some(slot) = ferric_usb_host::inventory::ss2000m_primary_ohci(super::super::pci_bus0)
        else { return UNKNOWN | 3; };
    let Some(initial) = snapshot(slot) else { return UNKNOWN | 3; };
    let cmd = u32::from(initial.command) << 16;
    if bound(slot) != Some(initial) { return cmd | 2; }
    if unsafe { usbstand_fres_ready() } != FRES_READY
        || unsafe { usbstand_fres_register(OWNER) } != 0
    { return cmd | 4; }
    let bdf = (u32::from(slot.device()) << 3) | u32::from(slot.function());
    let claimed = unsafe { usbstand_fres_claim(OWNER, PCI_RESOURCE, bdf, 0) } == 0;
    let mut page = 0;
    let mut status = 4;
    if claimed && bound(slot) == Some(initial) {
        let linear = unsafe { usbstand_ehci_reserve() };
        if !matches!(linear, 0 | u32::MAX) {
            page = linear;
            if page & 4095 == 0 && page.checked_add(4095).is_some()
                && bound(slot) == Some(initial)
                && unsafe { usbstand_ehci_commit(page, initial.bar0) } != 0
            {
                // Read only the bound controller before consuming the firmware
                // release latch, changing PCI COMMAND, or publishing DMA state.
                use ferric_usb_host::ohci_idle::{root_attachment, RootAttachment};
                let attachment = if bound(slot) != Some(initial) {
                    RootAttachment::Unknown
                } else if require_root_attachment {
                    root_attachment(&mut |off| unsafe {
                        core::ptr::read_volatile((page + off) as *const u32)
                    })
                } else {
                    RootAttachment::Present
                };
                if bound(slot) != Some(initial) {
                    status = 0x44;
                } else if attachment != RootAttachment::Present {
                    status = if attachment == RootAttachment::Empty { 0x43 } else { 0x44 };
                } else {
                    let mut io = Native { slot, initial, page, clock: Clock { last: None, cycles: 0 } };
                    status = match unsafe { (&mut *SESSION.0.get()).run(&mut io) } {
                        Outcome::AcknowledgedOnly => 0x40,
                        Outcome::AlreadyAttempted => 0x41,
                        Outcome::NoRequest(reason) => 0x50 | refusal(reason),
                        Outcome::StopAfterRequest(reason) => 0x60 | refusal(reason),
                    };
                    // After an ambiguous command, keep the interlock even when
                    // the backend rejected a last-moment identity recheck.
                    #[cfg(feature = "ss2000m-takeover")]
                    if status == 0x40 {
                        unsafe { *ACK_MAP.0.get() = Some(page); }
                    }
                    if status == 0x40 || status & 0xf0 == 0x60 {
                        unsafe { *RETAIN.0.get() = true; }
                        return cmd | status;
                    }
                }
            }
        }
    }
    // Before any attempted command, unwind in reverse order. Uncertain VMM
    // or broker cleanup keeps the module resident and prevents a second run.
    if (page != 0 && unsafe { usbstand_ehci_unmap(page) } != 1)
        || (claimed && unsafe { usbstand_fres_release(OWNER, PCI_RESOURCE, bdf, 0) } != 0)
        || unsafe { usbstand_fres_unregister(OWNER) } != 0
    {
        unsafe { *RETAIN.0.get() = true; }
        return cmd | 7;
    }
    cmd | status
}


#[cfg(feature = "ss2000m-takeover")]
pub(super) fn still_bound(slot: Slot, pci: PciSnapshot) -> bool {
    bound_command(slot, pci.command) == Some(pci)
}

#[cfg(feature = "ss2000m-takeover")]
pub(super) fn reach_off(slot: Slot, initial: PciSnapshot, require_root_attachment: bool) -> Result<(PciSnapshot, u32), u32> {
    use ferric_usb_host::{ohci_idle::{self, IdleError}, ohci_nec_transition::{self, Error, TransitionIo}};
    let code = release(require_root_attachment) & 0xff;
    if code != 0x40 {
        return Err(if usbstand_can_unload() == 0 { start_exit(7, code as u8) }
                   else { start_exit(4, code as u8) });
    }
    let Some(page) = (unsafe { (&mut *ACK_MAP.0.get()).take() }) else {
        return Err(start_exit(7, 0x41));
    };
    struct Edge { slot: Slot, original: PciSnapshot, page: u32 }
    impl TransitionIo for Edge {
        fn idle_under(&mut self, command: u16) -> Result<(), IdleError> {
            let pci = PciSnapshot { command, ..self.original };
            if !still_bound(self.slot, pci) { return Err(IdleError::StateChanged); }
            let result = ohci_idle::observe(&mut |off| unsafe {
                core::ptr::read_volatile((self.page + off) as *const u32)
            });
            if !still_bound(self.slot, pci) { return Err(IdleError::StateChanged); }
            result
        }
        fn clear_master_once(&mut self) -> bool {
            unsafe extern "C" { fn usbstand_set_command(cfg: u32, command: u32); }
            if self.idle_under(6).is_err() { return false; }
            // A 16-bit write to COMMAND only; no STATUS W1C or sibling access.
            unsafe { usbstand_set_command(0x8000_6004, 2); }
            still_bound(self.slot, PciSnapshot { command: 2, ..self.original })
        }
    }
    let mut edge = Edge { slot, original: initial, page };
    ohci_nec_transition::reach_master_off(&mut edge).map_err(|e| start_exit(7, match e {
        Error::Before(reason) => reason as u8,
        Error::CommandUnverified => 0x42,
        Error::After(reason) => 0x80 | reason as u8,
    }))?;
    Ok((PciSnapshot { command: 2, ..initial }, page))
}

#[cfg(feature = "ss2000m-takeover")]
pub(super) fn still_released(slot: Slot, pci: PciSnapshot, page: u32) -> bool {
    still_bound(slot, pci)
        && ferric_usb_host::ohci_idle::ownership_flags(&mut |off| unsafe {
            core::ptr::read_volatile((page + off) as *const u32)
        }).is_ok_and(|f| !f.routed_to_firmware && !f.emulation_enabled)
        && still_bound(slot, pci)
}
