// SPDX-License-Identifier: GPL-2.0-only
//! Separate review build. Only attaches to a pre-configured Toshiba rev01
//! codec behind the verified ALi router. Never enables IRQ or bus mastering.

use ferric_audio_core::{Irq11Plan, PirLocation, irq11_plan};
use ferric_audio_core::codec::{CodecIo, prepare_codec};
use ferric_audio_core::setup_gate::{self, Broker, Claim, Setup, State};
use core::cell::UnsafeCell;

const AUDIO: PirLocation = PirLocation { bus: 0, device: 6, function: 0 };
const OWNER: u32 = 0xfd0d;

// Zero: no held claims. One: retained / incomplete. Two: codec-only.
struct Grade(UnsafeCell<u32>);
// Jemm wrapper disables interrupts and calls on a single CPU. No reference
// to the grade escapes any entry point.
unsafe impl Sync for Grade {}
static GRADE: Grade = Grade(UnsafeCell::new(0));
fn grade() -> u32 { unsafe { *GRADE.0.get() } }
fn set_grade(value: u32) { unsafe { *GRADE.0.get() = value; } }
#[derive(Clone, Copy)]
struct Held {
    state: State,
    plan: Irq11Plan,
}
struct HeldCell(UnsafeCell<Option<Held>>);
unsafe impl Sync for HeldCell {}
static HELD: HeldCell = HeldCell(UnsafeCell::new(None));
const PCI: u32 = 1;
const IO: u32 = 2;
const IRQ: u32 = 3;

unsafe extern "C" {
    fn aud_setup_fres_ready() -> u32;
    fn aud_setup_fres_register(owner: u32) -> u32;
    fn aud_setup_fres_unregister(owner: u32) -> u32;
    fn aud_setup_fres_claim(owner: u32, kind: u32, a: u32, b: u32) -> u32;
    fn aud_setup_fres_release(owner: u32, kind: u32, a: u32, b: u32) -> u32;
    fn aud_setup_cfg_write(selector: u32, value: u32);
}

fn selector(slot: PirLocation, off: u8) -> u32 {
    0x8000_0000 | (u32::from(slot.bus) << 16) | (u32::from(slot.device) << 11)
        | (u32::from(slot.function) << 8) | u32::from(off)
}
fn cfg(slot: PirLocation, off: u8) -> Option<u32> {
    let value = unsafe { super::aud_preview_cfg_read(selector(slot, off)) };
    (value != u32::MAX).then_some(value)
}

fn in8(port: u16) -> u8 {
    let value;
    unsafe { core::arch::asm!("in al,dx", in("dx") port, out("al") value, options(nomem, nostack)); }
    value
}
fn in32(port: u16) -> u32 {
    let value;
    unsafe { core::arch::asm!("in eax,dx", in("dx") port, out("eax") value, options(nomem, nostack)); }
    value
}
fn out32(port: u16, value: u32) {
    unsafe { core::arch::asm!("out dx,eax", in("dx") port, in("eax") value, options(nomem, nostack)); }
}

fn pm_d0() -> Option<bool> {
    if cfg(AUDIO, 4)? & (1 << 20) == 0 { return None; }
    let mut off = cfg(AUDIO, 0x34)? as u8;
    let mut pm = None;
    for _ in 0..16 {
        if off == 0 { return pm; }
        if !(0x40..=0xf8).contains(&off) || off & 3 != 0 { return None; }
        let cap = cfg(AUDIO, off)?;
        if cap as u8 == 1 {
            if pm.is_some() { return None; }
            pm = Some(cfg(AUDIO, off + 4)? & 3 == 0);
        }
        off = (cap >> 8) as u8;
    }
    None
}

fn register_tuple(claim: Claim) -> (u32, u32, u32) {
    match claim {
        Claim::Pci(s) => (PCI, u32::from(s.bus) << 8 | u32::from(s.device) << 3 | u32::from(s.function), 0),
        Claim::Io256(base) => (IO, u32::from(base), 256),
        Claim::Irq11 => (IRQ, 11, 0),
    }
}

struct Native {
    bridge: PirLocation,
    base: u16,
    plan: Irq11Plan,
    original: Option<State>,
}
impl Broker for Native {
    fn register(&mut self) -> bool { unsafe { aud_setup_fres_register(OWNER) == 0 } }
    fn claim(&mut self, claim: Claim) -> bool {
        let (kind, a, b) = register_tuple(claim);
        unsafe { aud_setup_fres_claim(OWNER, kind, a, b) == 0 }
    }
    fn release(&mut self, claim: Claim) -> bool {
        let (kind, a, b) = register_tuple(claim);
        unsafe { aud_setup_fres_release(OWNER, kind, a, b) == 0 }
    }
    fn unregister(&mut self) -> bool { unsafe { aud_setup_fres_unregister(OWNER) == 0 } }
    fn observe(&mut self) -> Option<State> {
        if cfg(AUDIO, 0)? != 0x5451_10b9 || cfg(self.bridge, 0)? != 0x1533_10b9
            || cfg(AUDIO, 8)? != 0x0401_0001 || cfg(AUDIO, 0x2c)? != 0x0004_1179
            || cfg(AUDIO, 0x10)? != u32::from(self.base) | 1
        { return None; }
        let command = cfg(AUDIO, 4)? as u16;
        if command & 7 != 1 { return None; }
        Some(State {
            audio: AUDIO, bridge: self.bridge, base: self.base, command,
            irq_pin_line: cfg(AUDIO, 0x3c)? as u16,
            route_register: cfg(self.bridge, self.plan.router_register)?,
            d0: pm_d0()?,
            // The optional startup has no installed IRQ handler. Never unmask.
            interrupt_masked_level: in8(0xa1) & 8 != 0 && in8(0x4d1) & 8 != 0,
            voice_interrupt_enable: in32(self.base + 0xa4),
        })
    }
}

impl CodecIo for Native {
    fn config(&mut self, slot: PirLocation, off: u8) -> Option<u32> {
        if slot == AUDIO || slot == self.bridge { cfg(slot, off) } else { None }
    }
    fn write_config(&mut self, slot: PirLocation, off: u8, value: u32) -> bool {
        // Restrict writes to the two reset controls; never route IRQs,
        // assign a BAR, alter PM, or enable PCI command/bus mastering.
        let mask = if slot == self.bridge && off == 0x7c { 0x0800_0000 }
            else if slot == AUDIO && off == 0x44 { 0x000c_0000 }
            else { return false; };
        if self.observe() != self.original { return false; }
        let Some(prior) = cfg(slot, off) else { return false; };
        if (prior ^ value) & !mask != 0 { return false; }
        unsafe { aud_setup_cfg_write(selector(slot, off), value); }
        true
    }
    fn read_port(&mut self, port: u16) -> Option<u32> {
        match port.checked_sub(self.base) {
            Some(0x40 | 0x44 | 0xc8) => Some(in32(port)),
            _ => None,
        }
    }
    fn write_port(&mut self, port: u16, value: u32) -> bool {
        if !matches!(port.checked_sub(self.base), Some(0x40 | 0x44))
            || self.observe() != self.original
        { return false; }
        out32(port, value);
        true
    }
    fn delay_us(&mut self, microseconds: u32) -> bool {
        // Assumes the conventional DOS PIT0 setup (reload 0 / 65536,
        // mode 2 or 3). A shorter reload is not supported; small-reload
        // wraps can refuse. Never reprogram PIT or interrupt modes.
        // Require >=2.386 count steps/us (conservative for mode 2 or 3).
        fn sample() -> u16 {
            unsafe {
                core::arch::asm!("out dx,al", in("dx") 0x43u16, in("al") 0u8,
                    options(nomem, nostack));
            }
            u16::from_le_bytes([in8(0x40), in8(0x40)])
        }
        if microseconds > 5000 { return false; }
        let target = (microseconds * 2386).div_ceil(1000);
        let mut previous = sample();
        let mut elapsed = 0;
        for _ in 0..200_000 {
            let next = sample();
            let step = previous.wrapping_sub(next);
            if step >= 0x8000 { return false; }
            elapsed += u32::from(step);
            if elapsed >= target { return true; }
            previous = next;
        }
        false
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_once() -> u32 {
    if grade() != 0 { return 7; }
    if unsafe { aud_setup_fres_ready() } != 0x0001_0000 { return 4; }
    if cfg(AUDIO, 0) != Some(0x5451_10b9) { return 1; }
    let mut bridge = None;
    for device in 0..32 {
        let try0 = PirLocation { bus: 0, device, function: 0 };
        if cfg(try0, 0).is_none() { continue; }
        let max = if cfg(try0, 0x0c).is_some_and(|v| v & (1 << 23) != 0) { 8 } else { 1 };
        for function in 0..max {
            let slot = PirLocation { function, ..try0 };
            if cfg(slot, 0) == Some(0x1533_10b9) {
                if bridge.replace(slot).is_some() { return 2; }
            }
            if slot != AUDIO && cfg(slot, 0) == Some(0x5451_10b9) { return 2; }
        }
    }
    let Some(bridge) = bridge else { return 2; };
    let Some(bar) = cfg(AUDIO, 0x10) else { return 2; };
    let base = bar as u16 & 0xff00;
    if bar != u32::from(base) | 1 || !(0x1000..=0xfe00).contains(&base) { return 2; }
    let rom = unsafe { core::slice::from_raw_parts(0xf0000 as *const u8, 65536) };
    let Ok(plan) = irq11_plan(rom, bridge, AUDIO, 1) else { return 2; };
    let mut native = Native { bridge, base, plan, original: None };
    let Some(original) = native.observe() else { return 2; };
    native.original = Some(original);
    match setup_gate::enter(&mut native, original, plan,
        |native| native.delay_us(5000),
        |native| prepare_codec(native, AUDIO, bridge, base, false).is_ok())
    {
        Setup::ConfigRefused => 2,
        Setup::BrokerRefused => 4,
        Setup::Retained => { set_grade(1); 7 }
        Setup::CodecOnly => {
            unsafe { *HELD.0.get() = Some(Held { state: original, plan }); }
            set_grade(2);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_playback(out_port: *mut u32) -> u32 {
    if out_port.is_null() { return 1; }
    if grade() == 0 {
        let rc = aud_setup_once();
        if rc != 0 { return rc; }
    }
    if grade() != 2 { return 7; }
    let Some(held) = (unsafe { *HELD.0.get() }) else { set_grade(1); return 7; };
    let mut io = Native {
        bridge: held.state.bridge, base: held.state.base,
        plan: held.plan, original: Some(held.state),
    };
    if io.observe() != Some(held.state) {
        set_grade(1);
        return 7;
    }
    // Enable PCI bus mastering on 00:06.0 (I/O + Bus Master = 5) without echoing W1C status.
    let Some(cmd) = cfg(AUDIO, 4) else { set_grade(1); return 7; };
    if cmd & 7 != 1 { set_grade(1); return 7; }
    unsafe { aud_setup_cfg_write(selector(AUDIO, 4), (cmd & 0xffff) | 4); }
    if cfg(AUDIO, 4).is_none_or(|v| v & 7 != 5) {
        set_grade(1);
        return 7;
    }
    set_grade(3);
    unsafe { *out_port = u32::from(held.state.base); }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_grade() -> u32 {
    match grade() {
        0 => 1,
        1 => 3,
        3 => 4,
        _ => {
            if let Some(held) = unsafe { *HELD.0.get() } {
                let mut io = Native {
                    bridge: held.state.bridge, base: held.state.base,
                    plan: held.plan, original: Some(held.state),
                };
                if io.observe() == Some(held.state) { return 2; }
            }
            // A read-only downgrade never discards ownership after writes.
            set_grade(1);
            3
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_can_unload() -> u32 {
    u32::from(grade() == 0)
}
