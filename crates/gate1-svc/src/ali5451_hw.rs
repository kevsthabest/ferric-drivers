//! Shared ALi M5451 hardware preparation for the resident or VSBHDA path.
//! Register sequences come from the existing Ferric driver, which was
//! checked against Linux ali5451.c (c44104f3642d). No voice/DMA ownership here.

#[cfg(target_arch = "x86")]
use core::arch::asm;
use crate::{pci_read32, pci_write32};

pub const PCI_VID_ALI: u16 = 0x10B9;
pub const PCI_DID_M5451: u16 = 0x5451;
pub const PCI_DID_M1533: u16 = 0x1533;
pub const PCI_DID_M7101: u16 = 0x7101;

pub const ALI_5451_V02: u8 = 0x02;

/// Default 256-byte aligned PCI I/O BAR0 assigned when BIOS leaves BAR0=0.
pub const DEFAULT_M5451_IO_BASE: u16 = 0xE400;

pub const ALI_MPUR2: u16 = 0x22;
pub const ALI_AC97_WRITE: u16 = 0x40;
pub const ALI_AC97_READ: u16 = 0x44;
pub const ALI_STOP: u16 = 0x84;
pub const ALI_AINT: u16 = 0x98;
pub const ALI_AINTEN: u16 = 0xA4;
pub const ALI_VOLUME: u16 = 0xA8;
pub const ALI_STIMER: u16 = 0xC8;
pub const ALI_GLOBAL_CONTROL: u16 = 0xD4;
pub const STAGE_NOT_FOUND: u8 = 0;
pub const STAGE_BAR_FAIL: u8 = 1;
pub const STAGE_STIMER_DEAD: u8 = 3;
pub const STAGE_CODEC_TIMEOUT: u8 = 4;
pub const STAGE_READY: u8 = 5;
pub const AC97_MASTER: u16 = 0x02;
pub const AC97_HEADPHONE: u16 = 0x04;
pub const AC97_MASTER_MONO: u16 = 0x06;
pub const AC97_PCM: u16 = 0x18;
pub const AC97_POWERDOWN: u16 = 0x26;
pub const AC97_VENDOR_ID1: u16 = 0x7C;
pub const AC97_VENDOR_ID2: u16 = 0x7E;

/// 40-byte diagnostic & status structure returned to `AUDPROBE.COM`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AudioInfo {
    pub present: u8,       // +0x00
    pub stage: u8,         // +0x01
    pub bus: u8,           // +0x02
    pub devfn: u8,         // +0x03
    pub rev: u8,           // +0x04
    pub irq_line: u8,      // +0x05
    pub eapd_inv: u8,      // +0x06
    pub active: u8,        // +0x07
    pub io_base: u16,      // +0x08
    pub pwr_reg: u16,      // +0x0A
    pub codec_id: u32,     // +0x0C
    pub stimer_delta: u32, // +0x10
    pub cso_start: u16,    // +0x14
    pub cso_end: u16,      // +0x16
    pub cso_changes: u32,  // +0x18
    pub dma_phys: u32,     // +0x1C
    // Live stream telemetry, filled from current state on every snapshot
    // (previously the only irq11_count copy was the value frozen at
    // stream start, so AUDPROBE could not tell whether the 86 Hz
    // hardware path was actually pacing a running stream).
    pub irq11_count: u32,  // +0x20
    pub ring_mode: u8,     // +0x24: 0 = 512-frame IRQ ring, 1 = 4096-frame timer-poll ring
    pub reserved: [u8; 3],
}

const _: () = {
    assert!(core::mem::size_of::<AudioInfo>() == 40);
};

pub struct HardwareState {
    pub initialized: bool,
    pub present: bool,
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub rev: u8,
    pub irq_line: u8,
    pub io_base: u16,
    pub m1533_bdf: Option<(u8, u8, u8)>,
    pub m7101_bdf: Option<(u8, u8, u8)>,
    pub eapd_inv: bool,
    pub codec_id: u32,
    pub pwr_reg: u16,
    pub stimer_delta: u32,
    pub stage: u8,
    pub diag_gc_sts: u32,
}

impl HardwareState {
    pub const fn new() -> Self {
        Self {
            initialized: false,
            present: false,
            bus: 0,
            dev: 0,
            func: 0,
            rev: 0,
            irq_line: 0xFF,
            io_base: 0,
            m1533_bdf: None,
            m7101_bdf: None,
            eapd_inv: false,
            codec_id: 0,
            pwr_reg: 0,
            stimer_delta: 0,
            stage: STAGE_NOT_FOUND,
            diag_gc_sts: 0,
        }
    }

    pub fn info(&self) -> AudioInfo {
        AudioInfo {
            present: u8::from(self.present), stage: self.stage,
            bus: self.bus, devfn: (self.dev << 3) | (self.func & 7),
            rev: self.rev, irq_line: self.irq_line, eapd_inv: u8::from(self.eapd_inv),
            io_base: self.io_base, pwr_reg: self.pwr_reg, codec_id: self.codec_id,
            stimer_delta: self.stimer_delta, ..AudioInfo::default()
        }
    }
}

#[cfg(target_arch = "x86")]
#[inline]
pub unsafe fn io_outb(port: u16, val: u8) {
    unsafe { asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags)) };
}

#[cfg(not(target_arch = "x86"))]
#[inline]
pub unsafe fn io_outb(_port: u16, _val: u8) {}

#[cfg(target_arch = "x86")]
#[inline]
pub unsafe fn io_inl(port: u16) -> u32 {
    let v: u32;
    unsafe { asm!("in eax, dx", out("eax") v, in("dx") port, options(nomem, nostack, preserves_flags)) };
    v
}

#[cfg(not(target_arch = "x86"))]
#[inline]
pub unsafe fn io_inl(_port: u16) -> u32 {
    0
}

#[cfg(target_arch = "x86")]
#[inline]
pub unsafe fn io_outl(port: u16, val: u32) {
    unsafe { asm!("out dx, eax", in("dx") port, in("eax") val, options(nomem, nostack, preserves_flags)) };
}

#[cfg(not(target_arch = "x86"))]
#[inline]
pub unsafe fn io_outl(_port: u16, _val: u32) {}

/// Approximate microsecond delay using legacy ISA port 0x80 (~1 us per I/O write).
#[inline]
unsafe fn udelay(us: u32) {
    for _ in 0..us {
        unsafe { io_outb(0x80, 0) };
    }
}

#[inline]
pub unsafe fn mdelay(ms: u32) {
    for _ in 0..ms {
        unsafe { udelay(1000) };
    }
}

/// Pack ALi M5451 AC'97 write command dword (`ali5451.c` lines 340-345).
pub const fn pack_ac97_write(reg: u16, val: u16, secondary: bool, rev: u8) -> u32 {
    let mut dw = ((reg & 0x7F) as u32) | 0x8000 | ((val as u32) << 16);
    if secondary {
        dw |= 0x0080;
    }
    if rev == ALI_5451_V02 {
        dw |= 0x0100;
    }
    dw
}

/// Pack ALi M5451 AC'97 read command dword (`ali5451.c` lines 372-375).
pub const fn pack_ac97_read(reg: u16, secondary: bool) -> u32 {
    let mut dw = ((reg & 0x7F) as u32) | 0x8000;
    if secondary {
        dw |= 0x0080;
    }
    dw
}

unsafe fn find_pci_device(vid: u16, did: u16) -> Option<(u8, u8, u8)> {
    let want = ((did as u32) << 16) | (vid as u32);
    for dev in 0..32u8 {
        let id0 = unsafe { pci_read32(0, dev, 0, 0x00) };
        if id0 == 0xFFFF_FFFF {
            continue;
        }
        if id0 == want {
            return Some((0, dev, 0));
        }
        let hdr = (unsafe { pci_read32(0, dev, 0, 0x0C) } >> 16) as u8;
        if (hdr & 0x80) != 0 {
            for func in 1..8u8 {
                if unsafe { pci_read32(0, dev, func, 0x00) } == want {
                    return Some((0, dev, func));
                }
            }
        }
    }
    None
}

/// Ensure PCI Power Management D0 state if PM capability is present.
unsafe fn ensure_pci_d0(bus: u8, dev: u8, func: u8) {
    let sts = (unsafe { pci_read32(bus, dev, func, 0x04) } >> 16) as u16;
    if (sts & 0x0010) == 0 {
        return;
    }
    let mut ptr = (unsafe { pci_read32(bus, dev, func, 0x34) } & 0xFC) as u8;
    let mut guard = 0u8;
    while ptr >= 0x40 && guard < 16 {
        guard += 1;
        let cap = unsafe { pci_read32(bus, dev, func, ptr) };
        if (cap & 0xFF) == 0x01 {
            let pmcsr = unsafe { pci_read32(bus, dev, func, ptr + 4) };
            if (pmcsr & 0x03) != 0 {
                unsafe {
                    pci_write32(bus, dev, func, ptr + 4, pmcsr & !0x03);
                    mdelay(10);
                }
            }
            return;
        }
        ptr = ((cap >> 8) & 0xFC) as u8;
    }
}

unsafe fn codec_ready(io_base: u16, reg_port: u16) -> bool {
    for _ in 0..250u32 {
        let res = unsafe { io_inl(io_base + reg_port) };
        if (res & 0x8000) == 0 {
            return true;
        }
        unsafe { udelay(200) };
    }
    let res = unsafe { io_inl(io_base + reg_port) };
    unsafe { io_outl(io_base + reg_port, res & !0x8000) };
    false
}

unsafe fn stimer_ready(io_base: u16) -> bool {
    let t1 = unsafe { io_inl(io_base + ALI_STIMER) };
    for _ in 0..500u32 {
        let t2 = unsafe { io_inl(io_base + ALI_STIMER) };
        if t2 != t1 {
            return true;
        }
        unsafe { udelay(50) };
    }
    false
}

pub unsafe fn ac97_write(io_base: u16, rev: u8, reg: u16, val: u16) -> bool {
    if reg >= 0x80 {
        return false;
    }
    if !unsafe { codec_ready(io_base, ALI_AC97_WRITE) } {
        return false;
    }
    if !unsafe { stimer_ready(io_base) } {
        return false;
    }
    let dw = pack_ac97_write(reg, val, false, rev);
    unsafe { io_outl(io_base + ALI_AC97_WRITE, dw) };
    true
}

pub unsafe fn ac97_read(io_base: u16, rev: u8, reg: u16) -> u16 {
    if reg >= 0x80 {
        return 0xFFFF;
    }
    let port = if rev == ALI_5451_V02 {
        ALI_AC97_WRITE
    } else {
        ALI_AC97_READ
    };
    if !unsafe { codec_ready(io_base, port) } {
        return 0xFFFF;
    }
    if !unsafe { stimer_ready(io_base) } {
        return 0xFFFF;
    }
    let dw = pack_ac97_read(reg, false);
    unsafe { io_outl(io_base + port, dw) };
    if !unsafe { stimer_ready(io_base) } {
        return 0xFFFF;
    }
    if !unsafe { codec_ready(io_base, port) } {
        return 0xFFFF;
    }
    ((unsafe { io_inl(io_base + port) } >> 16) & 0xFFFF) as u16
}

unsafe fn reset_5451(st: &HardwareState) -> (bool, u16) {
    // 1. Pulse M1533 southbridge AC'97 reset bit (0x7C bit 27)
    if let Some((b, d, f)) = st.m1533_bdf {
        unsafe {
            let v = pci_read32(b, d, f, 0x7C);
            pci_write32(b, d, f, 0x7C, v | 0x0800_0000);
            mdelay(5);
            let v2 = pci_read32(b, d, f, 0x7C);
            pci_write32(b, d, f, 0x7C, v2 & 0xF7FF_FFFF);
            mdelay(5);
        }
    }

    // 2. Pulse M5451 PCI config 0x44 bits 19:18
    unsafe {
        let v = pci_read32(st.bus, st.dev, st.func, 0x44);
        pci_write32(st.bus, st.dev, st.func, 0x44, v | 0x000C_0000);
        udelay(500);
        let v2 = pci_read32(st.bus, st.dev, st.func, 0x44);
        pci_write32(st.bus, st.dev, st.func, 0x44, v2 & 0xFFFB_FFFF);
        mdelay(5);
    }

    // 3. Poll AC97_POWERDOWN (0x26) until ADC/DAC/ANL/REF ready (low nibble == 0xF)
    let mut last = 0xFFFFu16;
    for _ in 0..200u32 {
        last = unsafe { ac97_read(st.io_base, st.rev, AC97_POWERDOWN) };
        if last != 0xFFFF && (last & 0x000F) == 0x000F {
            return (true, last);
        }
        unsafe { mdelay(5) };
    }
    (false, last)
}

pub unsafe fn configure_mixer(io_base: u16, rev: u8, eapd_inv: bool) -> u16 {
    let pwr_val: u16 = if eapd_inv { 0x8000 } else { 0x0000 };
    unsafe {
        ac97_write(io_base, rev, AC97_POWERDOWN, pwr_val);
        mdelay(5);
        // Unmute Master, Headphone/Aux, Mono Out, and PCM Out at comfortable levels
        ac97_write(io_base, rev, AC97_MASTER, 0x0606);
        ac97_write(io_base, rev, AC97_HEADPHONE, 0x0606);
        ac97_write(io_base, rev, AC97_MASTER_MONO, 0x0006);
        ac97_write(io_base, rev, AC97_PCM, 0x0808);
        ac97_read(io_base, rev, AC97_POWERDOWN)
    }
}

pub fn route_audio_irq(st: &mut HardwareState) {
    // Route ALi M5451 (00:06.0 INTA#) onto shared level-triggered PCI IRQ 11
    // (nibble 0x09 in ALi M1533 irqmap). Scan BIOS ROM 0xF0000..0xFFFF0 for
    // the $PIR PCI IRQ Routing Table to get the exact M1533 link byte for
    // 00:06.0 INTA#, then apply Linux's exact pirq_ali_set(0x48, link-1, 9).
    let mut pir_link: u8 = 0;
    let mut pir_bmap: u16 = 0;
    unsafe {
        let mut off = 0x000F_0000usize;
        while off < 0x000F_FFF0 {
            let sig = core::ptr::read_volatile(off as *const u32);
            if sig == 0x5249_5024 {
                let sz = core::ptr::read_volatile((off + 6) as *const u16) as usize;
                if sz >= 32 && sz <= 4096 && (off + sz) <= 0x0010_0000 {
                    let mut sum: u8 = 0;
                    for i in 0..sz {
                        sum = sum.wrapping_add(core::ptr::read_volatile((off + i) as *const u8));
                    }
                    if sum == 0 {
                        let mut e = off + 32;
                        while e + 16 <= off + sz {
                            let eb = core::ptr::read_volatile(e as *const u8);
                            let ed = core::ptr::read_volatile((e + 1) as *const u8) >> 3;
                            if eb == st.bus && ed == st.dev {
                                pir_link = core::ptr::read_volatile((e + 2) as *const u8);
                                pir_bmap = u16::from_le_bytes([
                                    core::ptr::read_volatile((e + 3) as *const u8),
                                    core::ptr::read_volatile((e + 4) as *const u8),
                                ]);
                                break;
                            }
                            e += 16;
                        }
                        break;
                    }
                }
            }
            off += 16;
        }
    }
    st.diag_gc_sts = ((pir_link as u32) << 16) | (pir_bmap as u32);

    if let Some((b, d, f)) = st.m1533_bdf {
        unsafe {
            if pir_link >= 1 && pir_link <= 16 {
                let nr = (pir_link - 1) as u8;
                let reg = 0x48u8 + (nr >> 1);
                let aligned = reg & 0xFC;
                let byte_shift = ((reg & 3) as u32) * 8;
                let nib_shift = byte_shift + if (nr & 1) != 0 { 4 } else { 0 };
                let dw = pci_read32(b, d, f, aligned);
                let new_dw = (dw & !(0x0Fu32 << nib_shift)) | (0x09u32 << nib_shift);
                pci_write32(b, d, f, aligned, new_dw);
            } else if pir_link >= 0x40 && pir_link <= 0x7F {
                let aligned = pir_link & 0xFC;
                let byte_shift = ((pir_link & 3) as u32) * 8;
                let dw = pci_read32(b, d, f, aligned);
                let new_dw = (dw & !(0x0Fu32 << byte_shift)) | (0x09u32 << byte_shift);
                pci_write32(b, d, f, aligned, new_dw);
            } else {
                let r74 = pci_read32(b, d, f, 0x74);
                let new74 = (r74 & 0xFFFF_F0F0) | 0x0000_0909;
                pci_write32(b, d, f, 0x74, new74);
            }
            let r3c = pci_read32(st.bus, st.dev, st.func, 0x3C);
            pci_write32(st.bus, st.dev, st.func, 0x3C, (r3c & 0xFFFF_FF00) | 11);
            st.irq_line = 11;
            // Unmask IRQ 11 on slave PIC (0xA1 bit 3) and cascade IRQ 2 on master PIC (0x21 bit 2)
            let m2 = crate::inb(0xA1);
            io_outb(0xA1, m2 & !0x08);
            let m1 = crate::inb(0x21);
            io_outb(0x21, m1 & !0x04);
        }
    }
}

/// Discover the controller and enable its existing PCI I/O path.
pub fn open(st: &mut HardwareState, eapd_inv: bool, expected: Option<(u8, u8, u8)>) -> u32 {
    // 1. Locate ALi M5451 + M1533 + M7101
    let (bus, dev, func) = match unsafe { find_pci_device(PCI_VID_ALI, PCI_DID_M5451) } {
        Some(bdf) if expected.is_none() || expected == Some(bdf) => bdf,
        _ => {
            st.present = false;
            st.stage = STAGE_NOT_FOUND;
            return 1;
        }
    };

    st.present = true;
    st.bus = bus;
    st.dev = dev;
    st.func = func;
    st.m1533_bdf = unsafe { find_pci_device(PCI_VID_ALI, PCI_DID_M1533) };
    st.m7101_bdf = unsafe { find_pci_device(PCI_VID_ALI, PCI_DID_M7101) };
    st.rev = (unsafe { pci_read32(bus, dev, func, 0x08) } & 0xFF) as u8;
    st.irq_line = (unsafe { pci_read32(bus, dev, func, 0x3C) } & 0xFF) as u8;
    st.eapd_inv = eapd_inv;

    // 2. Ensure PCI D0, BAR0 I/O space, Command (IO | MASTER), and Latency Timer
    unsafe { ensure_pci_d0(bus, dev, func) };

    let mut bar0 = unsafe { pci_read32(bus, dev, func, 0x10) };
    let mut io_base = (bar0 & 0xFF00) as u16;
    if io_base == 0 {
        unsafe {
            pci_write32(bus, dev, func, 0x10, (DEFAULT_M5451_IO_BASE as u32) | 1);
            bar0 = pci_read32(bus, dev, func, 0x10);
        }
        io_base = (bar0 & 0xFF00) as u16;
    }
    if io_base == 0 || io_base == 0xFF00 {
        st.stage = STAGE_BAR_FAIL;
        return 2;
    }
    st.io_base = io_base;

    unsafe {
        let cmd = (pci_read32(bus, dev, func, 0x04) & 0xFFFF) as u16;
        pci_write32(bus, dev, func, 0x04, (cmd | 0x0005) as u32);
        let clt = pci_read32(bus, dev, func, 0x0C);
        if ((clt >> 8) & 0xFF) == 0 {
            pci_write32(bus, dev, func, 0x0C, (clt & 0xFFFF_00FF) | 0x0000_4000);
        }
    }

    0
}

/// Reset and prepare the codec. The caller must already own the controller.
pub fn setup_codec(st: &mut HardwareState) -> u32 {
    let (bus, dev, func, io_base, eapd_inv) = (st.bus, st.dev, st.func, st.io_base, st.eapd_inv);
    // 4. Cold reset M1533 + M5451 and verify STIMER + AC'97 codec
    let (reset_ok, pwr_after_reset) = unsafe { reset_5451(st) };

    // V02 chipset hooks (ali5451.c lines 1909-1919)
    if st.rev == ALI_5451_V02 {
        if let Some((b, d, f)) = st.m1533_bdf {
            unsafe {
                let r = pci_read32(b, d, f, 0x58);
                pci_write32(b, d, f, 0x58, r | 0x0000_8000); // byte 0x59 |= 0x80
            }
        }
        if let Some((b, d, f)) = st.m7101_bdf {
            unsafe {
                let r = pci_read32(b, d, f, 0xB8);
                pci_write32(b, d, f, 0xB8, r | 0x0000_0020); // byte 0xB8 |= 0x20
            }
        }
    }

    // Legacy & global control init (ali5451.c lines 1921-1930)
    unsafe {
        let mut legacy = pci_read32(bus, dev, func, 0x44);
        legacy &= 0xFF00_FF00;
        legacy |= 0x0008_00AA;
        pci_write32(bus, dev, func, 0x44, legacy);
    }

    unsafe {
        io_outl(io_base + ALI_STOP, 0xFFFF_FFFF);
        io_outl(io_base + ALI_GLOBAL_CONTROL, 0x8000_0001);
        io_outl(io_base + ALI_AINTEN, 0x0000_0000);
        io_outl(io_base + ALI_AINT, 0xFFFF_FFFF);
        io_outl(io_base + ALI_VOLUME, 0x0000_0000);
        io_outb(io_base + ALI_MPUR2, 0x10);
    }

    // Measure STIMER tick delta over ~2 ms
    let t1 = unsafe { io_inl(io_base + ALI_STIMER) };
    unsafe { mdelay(2) };
    let t2 = unsafe { io_inl(io_base + ALI_STIMER) };
    st.stimer_delta = t2.wrapping_sub(t1);
    if st.stimer_delta == 0 {
        st.pwr_reg = pwr_after_reset;
        st.stage = STAGE_STIMER_DEAD;
        return 4;
    }

    // Read AC'97 Vendor ID1/ID2 and configure mixer
    let id1 = unsafe { ac97_read(io_base, st.rev, AC97_VENDOR_ID1) };
    let id2 = unsafe { ac97_read(io_base, st.rev, AC97_VENDOR_ID2) };
    st.codec_id = ((id1 as u32) << 16) | (id2 as u32);
    st.pwr_reg = unsafe { configure_mixer(io_base, st.rev, eapd_inv) };

    st.initialized = true;
    st.stage = if reset_ok || (st.pwr_reg != 0xFFFF && (st.pwr_reg & 0x000F) == 0x000F) {
        STAGE_READY
    } else {
        STAGE_CODEC_TIMEOUT
    };

    if st.stage == STAGE_READY { 0 } else { 5 }
}
