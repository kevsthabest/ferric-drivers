// SPDX-License-Identifier: GPL-2.0-only
//! Separate review build. Only attaches to a pre-configured Toshiba rev01
//! codec behind the verified ALi router. Never enables IRQ or bus mastering.

use ferric_audio_core::{Irq11Plan, PirLocation, irq11_plan, option1_audio_legacy_config, option1_local_audio_reset};
use ferric_audio_core::codec::{CodecIo, prepare_codec};
use ferric_audio_core::cold_start::{self, BusWrite, ExclusiveResources, ModelIo, Outcome, Snapshot, Write};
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
// Scoped audio reservation, promoted before any controller write.
#[derive(Clone, Copy)]
struct Preflight { token: u16, route: Snapshot, plan: Irq11Plan, playback_held: bool, legacy_attempted: bool, synth_granted: bool }
struct PreflightState { next: u16, held: Option<Preflight> }
struct PreflightCell(UnsafeCell<PreflightState>);
unsafe impl Sync for PreflightCell {} // Same serialized Jemm entry as GRADE.
static PREFLIGHT: PreflightCell = PreflightCell(UnsafeCell::new(
    PreflightState { next: 1, held: None }
));
fn preflight_held() -> bool { unsafe { (*PREFLIGHT.0.get()).held.is_some() } }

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

fn discover_bridge() -> Option<PirLocation> {
    let mut bridge = None;
    for device in 0..32 {
        let try0 = PirLocation { bus: 0, device, function: 0 };
        if cfg(try0, 0).is_none() { continue; }
        let max = if cfg(try0, 0x0c).is_some_and(|v| v & (1 << 23) != 0) { 8 } else { 1 };
        for function in 0..max {
            let slot = PirLocation { function, ..try0 };
            if cfg(slot, 0) == Some(0x1533_10b9) {
                if bridge.replace(slot).is_some() { return None; }
            }
            if slot != AUDIO && cfg(slot, 0) == Some(0x5451_10b9) { return None; }
        }
    }
    bridge
}

fn cold_snapshot(bridge: PirLocation, plan: Irq11Plan) -> Option<Snapshot> {
    Some(Snapshot {
        audio: AUDIO, bridge, audio_id: cfg(AUDIO, 0)?, bridge_id: cfg(bridge, 0)?,
        audio_class_rev: cfg(AUDIO, 8)?, audio_subsystem: cfg(AUDIO, 0x2c)?,
        bar: cfg(AUDIO, 0x10)?, command: cfg(AUDIO, 4)? as u16,
        irq_pin_line: cfg(AUDIO, 0x3c)? as u16, route_register: cfg(bridge, plan.router_register)?,
        slave_mask: in8(0xa1), elcr_high: in8(0x4d1), d0: pm_d0()?,
    })
}

/* This is the actual typed ALi resource transport; the approved,
 * same-boot exclusivity witness is deliberately not provided by the JLM
 * ABI. Ordinary PCI enumeration and an FD0B claim are not that proof. */
struct NativeCold<F> {
    native: Native,
    witness: F,
}
impl<F: FnMut(ExclusiveResources) -> bool> ModelIo for NativeCold<F> {
    fn observe(&mut self, route_offset: u8) -> Option<Snapshot> {
        if route_offset != self.native.plan.router_register { return None; }
        cold_snapshot(self.native.bridge, self.native.plan)
    }
    fn resources_clear(&mut self, resources: ExclusiveResources) -> bool {
        resources.base == self.native.base && resources.link == self.native.plan &&
            (self.witness)(resources)
    }
    fn register(&mut self) -> bool { self.native.register() }
    fn claim(&mut self, claim: Claim) -> bool { self.native.claim(claim) }
    fn release(&mut self, claim: Claim) -> bool { self.native.release(claim) }
    fn unregister(&mut self) -> bool { self.native.unregister() }
    fn write(&mut self, op: Write) -> bool {
        let resources = ExclusiveResources { base: self.native.base, link: self.native.plan };
        if !self.resources_clear(resources) { return false; }
        let Some(before) = self.observe(resources.link.router_register) else { return false; };
        let Some(access) = op.resolve(before, resources) else { return false; };
        write_cold_register(access);
        true
    }
    fn voice_interrupt_enable(&mut self, base: u16) -> Option<u32> {
        let live = self.observe(self.native.plan.router_register)?;
        if base != self.native.base || live.bar != u32::from(base) | 1 || live.command != 1 {
            return None;
        }
        Some(in32(base + 0xa4))
    }
}

// Caller is serialized by the Jemm dispatch wrapper. Preserve the PCI
// address latch and never touch status/pin bytes through wide writes.
fn write_cold_register(op: BusWrite) {
    fn out8(port: u16, value: u8) {
        unsafe { core::arch::asm!("out dx,al", in("dx") port, in("al") value, options(nomem, nostack)); }
    }
    fn out16(port: u16, value: u16) {
        unsafe { core::arch::asm!("out dx,ax", in("dx") port, in("ax") value, options(nomem, nostack)); }
    }
    match op {
        BusWrite::Pci32(slot, offset, value) => unsafe {
            aud_setup_cfg_write(selector(slot, offset), value);
        },
        BusWrite::Pci16(slot, offset, value) => {
            let restore = in32(0xcf8);
            out32(0xcf8, selector(slot, offset & !3));
            out16(0xcfc + u16::from(offset & 2), value);
            out32(0xcf8, restore);
        }
        BusWrite::Pci8(slot, offset, value) => {
            let restore = in32(0xcf8);
            out32(0xcf8, selector(slot, offset & !3));
            out8(0xcfc + u16::from(offset & 3), value);
            out32(0xcf8, restore);
        }
        BusWrite::Port8(port, value) => out8(port, value),
    }
}

/* No direct DOS entry point. Future admission must supply independently
 * verified live ownership for the whole route and masked physical IRQ. */
#[allow(dead_code)]
fn setup_cold(base: u16, witness: impl FnMut(ExclusiveResources) -> bool) -> u32 {
    if grade() != 0 { return 7; }
    if unsafe { aud_setup_fres_ready() } != 0x0001_0000 { return 4; }
    let Some(bridge) = discover_bridge() else { return 2; };
    let rom = unsafe { core::slice::from_raw_parts(0xf0000 as *const u8, 65536) };
    let Ok(plan) = irq11_plan(rom, bridge, AUDIO, 1) else { return 2; };
    let Some(original) = cold_snapshot(bridge, plan) else { return 2; };
    let mut io = NativeCold { native: Native { bridge, base, plan, original: None }, witness };
    if !original.admits(plan) || !io.resources_clear(ExclusiveResources { base, link: plan })
        || !io.native.delay_us(5000)
    { return 2; }
    let state = match cold_start::prepare(&mut io, rom, original, base) {
        Outcome::Refused => return 2,
        Outcome::BrokerRefused => return 4,
        Outcome::Retained => { set_grade(1); return 7; }
        Outcome::CodecInput(state) => state,
    };
    // The cold transaction already claimed these exact resources. Go
    // directly to codec setup under those claims, not setup_gate::enter.
    set_grade(1);
    io.native.original = Some(state);
    if !io.resources_clear(ExclusiveResources { base, link: plan })
        || io.native.observe() != Some(state)
        || prepare_codec(&mut io.native, AUDIO, bridge, base, false).is_err()
        || io.native.observe() != Some(state)
    { return 7; }
    unsafe { *HELD.0.get() = Some(Held { state, plan }); }
    set_grade(2);
    0
}

/* No I/O decode, PCI command/route write, claim, PIT or controller access.
 * 6 means the exact cold prerequisite shape was observed, not approval. */
#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_cold_check() -> u32 {
    if grade() != 0 { return 7; }
    if cfg(AUDIO, 0) != Some(0x5451_10b9) { return 1; }
    let Some(bridge) = discover_bridge() else { return 2; };
    let rom = unsafe { core::slice::from_raw_parts(0xf0000 as *const u8, 65536) };
    let Ok(plan) = irq11_plan(rom, bridge, AUDIO, 1) else { return 2; };
    if cold_snapshot(bridge, plan).is_some_and(|state| state.admits(plan)) { 6 } else { 2 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn aud_setup_evidence(out: *mut u32) -> u32 {
    // Private result storage is on the JLM's own stack, not DOS memory.
    // No broker claims, codec ports, CFC writes, PIT changes, or DMA setup.
    if grade() != 0 { return 7; }
    if cfg(AUDIO, 0) != Some(0x5451_10b9) { return 1; }
    let Some(bridge) = discover_bridge() else { return 2; };
    let rom = unsafe { core::slice::from_raw_parts(0xf0000 as *const u8, 65536) };
    let Ok(plan) = irq11_plan(rom, bridge, AUDIO, 1) else { return 2; };
    let Some(s) = cold_snapshot(bridge, plan) else { return 2; };
    if s.audio_id != 0x5451_10b9 || s.bridge_id != 0x1533_10b9 ||
        s.audio_class_rev != 0x0401_0001 || s.audio_subsystem != 0x0004_1179 ||
        s.irq_pin_line >> 8 != 1 || cold_snapshot(bridge, plan) != Some(s)
    { return 2; }
    let devfn = u32::from(bridge.device) << 3 | u32::from(bridge.function);
    let details = u32::from(plan.router_register) | (plan.selector_shift() << 8) |
        (devfn << 16) | (u32::from(s.d0) << 24);
    unsafe {
        out.add(0).write(s.bar);
        out.add(1).write(u32::from(s.command) | (u32::from(s.irq_pin_line) << 16));
        out.add(2).write(s.route_register);
        out.add(3).write(details);
    }
    // AX=0 means observed, never release/ownership/idle/admission.
    (u32::from(s.slave_mask) << 16) | (u32::from(s.elcr_high) << 24)
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_once() -> u32 {
    if grade() != 0 || preflight_held() { return 7; }
    if unsafe { aud_setup_fres_ready() } != 0x0001_0000 { return 4; }
    if cfg(AUDIO, 0) != Some(0x5451_10b9) { return 1; }
    let Some(bridge) = discover_bridge() else { return 2; };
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

// Scalar status only: no foreign pointer, IRQ/DMA permission or claims.
#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_route() -> u32 {
    if grade() != 2 || unsafe { aud_setup_fres_ready() } != 0x0001_0000 {
        return 0;
    }
    let Some(held) = (unsafe { *HELD.0.get() }) else { return 0; };
    let mut io = Native {
        bridge: held.state.bridge, base: held.state.base,
        plan: held.plan, original: Some(held.state),
    };
    if io.observe() == Some(held.state) {
        u32::from(held.state.base)
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_grade() -> u32 {
    match grade() {
        0 => 1,
        1 => 3,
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
    u32::from(grade() == 0 && !preflight_held())
}

fn prerouted(s: Snapshot, plan: Irq11Plan) -> bool {
    s.audio == AUDIO && s.bridge == (PirLocation { bus: 0, device: 7, function: 0 }) &&
    s.audio_id == 0x5451_10b9 && s.bridge_id == 0x1533_10b9 &&
    s.audio_class_rev == 0x0401_0001 && s.audio_subsystem == 0x0004_1179 &&
    s.bar == 0xed01 && s.command == 7 && s.irq_pin_line == 0x010b && s.d0 &&
    s.slave_mask & s.elcr_high & 8 != 0 &&
    plan.router_register == 0x48 && plan.selector_shift() == 28 &&
    s.route_register == plan.replace_route(s.route_register)
}

const PREFLIGHT_CLAIMS: [Claim; 2] = [Claim::Pci(AUDIO), Claim::Io256(0xed00)];

fn preflight_rollback(count: usize) -> bool {
    for claim in PREFLIGHT_CLAIMS[..count].iter().rev().copied() {
        let (kind, a, b) = register_tuple(claim);
        if unsafe { aud_setup_fres_release(OWNER, kind, a, b) } != 0 { return false; }
    }
    unsafe { aud_setup_fres_unregister(OWNER) == 0 }
}

fn preflight_route() -> Result<(Snapshot, Irq11Plan), u32> {
    if cfg(AUDIO, 0) != Some(0x5451_10b9) { return Err(1); }
    if unsafe { aud_setup_fres_ready() } != 0x0001_0000 { return Err(4); }
    let bridge = discover_bridge().ok_or(2u32)?;
    let rom = unsafe { core::slice::from_raw_parts(0xf0000 as *const u8, 65536) };
    let plan = irq11_plan(rom, bridge, AUDIO, 1).map_err(|_| 2u32)?;
    let route = cold_snapshot(bridge, plan).ok_or(2u32)?;
    if !prerouted(route, plan) || cold_snapshot(bridge, plan) != Some(route) {
        return Err(2);
    }
    Ok((route, plan))
}

// Packed AX status, BX payload on success. No foreign pointers. The token
// is a same-boot generation, not a security boundary for arbitrary DOS code.
// The broker excludes other participating drivers; we do not claim IRQ11
// or the southbridge. Op 6 alone can apply the existing Option 1 audio
// device reset and function config; no bridge reset, IRQ reroute,
// START, STOP or PIC changes.
#[unsafe(no_mangle)]
pub extern "C" fn aud_setup_preflight(op: u32, token: u32) -> u32 {
    if op == 0 { return if token == 0 { 4 << 16 } else { 4 }; }
    if grade() != 0 { return 7; }
    if op == 5 {
        if token != 0 || preflight_held() { return 7; }
        return match preflight_route() { Ok(_) => 1 << 16, Err(status) => status };
    }
    if op == 1 {
        if token != 0 || preflight_held() { return 7; }
        let (route, plan) = match preflight_route() {
            Ok(route) => route, Err(status) => return status,
        };
        let next = unsafe { (*PREFLIGHT.0.get()).next };
        if next == 0 { return 7; }
        if unsafe { aud_setup_fres_register(OWNER) } != 0 { return 4; }
        for (i, claim) in PREFLIGHT_CLAIMS.iter().copied().enumerate() {
            let (kind, a, b) = register_tuple(claim);
            if unsafe { aud_setup_fres_claim(OWNER, kind, a, b) } != 0 {
                if preflight_rollback(i) { return 4; }
                set_grade(1);
                return 7;
            }
        }
        if cold_snapshot(route.bridge, plan) != Some(route) {
            if preflight_rollback(PREFLIGHT_CLAIMS.len()) { return 2; }
            set_grade(1);
            return 7;
        }
        unsafe {
            (*PREFLIGHT.0.get()).next = next.wrapping_add(1);
            (*PREFLIGHT.0.get()).held = Some(Preflight { token: next, route, plan, playback_held: false, legacy_attempted: false, synth_granted: false });
        }
        return u32::from(next) << 16;
    }
    if !matches!(op, 2 | 3 | 4 | 6 | 7 | 8) { return 4; }
    let Some(prior) = (unsafe { (*PREFLIGHT.0.get()).held }) else { return 4; };
    if token != u32::from(prior.token) { return 4; }
    if unsafe { aud_setup_fres_ready() } != 0x0001_0000 { set_grade(1); return 7; }
    if op == 2 {
        return if cold_snapshot(prior.route.bridge, prior.plan) == Some(prior.route) {
            token << 16
        } else { 2 };
    }
    if op == 4 {
        // Transition before any codec or DMA write. Never allow a later
        // ordinary release to undo this reservation, even after a fault.
        if prior.playback_held || cold_snapshot(prior.route.bridge, prior.plan) != Some(prior.route) {
            return 7;
        }
        unsafe { (*PREFLIGHT.0.get()).held = Some(Preflight { playback_held: true, ..prior }); }
        return token << 16;
    }
    if op == 7 || op == 8 {
        // Explicit experimental grant: no writes to controller, PCI, or PIC.
        // The endpoint is already exclusively reserved in FRES. Only voice 0
        // may be live and voice 1's interrupt must not be pending or enabled.
        if !prior.playback_held || !prior.legacy_attempted || prior.synth_granted ||
            cold_snapshot(prior.route.bridge, prior.plan) != Some(prior.route) ||
            in32(0xed80) != 1 || in32(0xed84) != 1 || in32(0xeda4) != 1 ||
            in32(0xed98) & !1 != 0 || in32(0xeda0) & 31 != 0
        {
            return 7;
        }
        unsafe { (*PREFLIGHT.0.get()).held = Some(Preflight { synth_granted: true, ..prior }); }
        return if op == 7 { 3 << 16 } else { 0x4d32 << 16 }; // bounded builtin synth profile
    }
    if op == 6 {
        // Only the already-promoted, idle 00:06.0 audio function. The
        // loader also holds the mapped ring and has not issued START yet.
        let unchanged = || cold_snapshot(prior.route.bridge, prior.plan) == Some(prior.route);
        let quiet = |timer_only| in32(0xed80) == 0 && in32(0xed84) == 0 &&
            in32(0xed98) == 0 && in32(0xeda4) == 0 && {
                let status = in32(0xedb0);
                status != u32::MAX && (status & 0x0300_8fff == 0 || (timer_only && status == 0x8000))
            };
        if !prior.playback_held || prior.legacy_attempted || !unchanged() || !quiet(false) {
            return 7;
        }
        let Some(before) = cfg(AUDIO, 0x44) else { return 7; };
        let Some(next) = option1_audio_legacy_config(before) else { return 7; };
        if !unchanged() || !quiet(false) || cfg(AUDIO, 0x44) != Some(before) { return 7; }
        unsafe { (*PREFLIGHT.0.get()).held = Some(Preflight { legacy_attempted: true, ..prior }); }
        let mut clock = Native {
            bridge: prior.route.bridge, base: 0xed00, plan: prior.plan, original: None,
        };
        let pulsed = option1_local_audio_reset(before, || cfg(AUDIO, 0x44), |expected, value| {
            // During reset do not use a codec register as a witness.
            // Verify the same function and route before either config write.
            if !unchanged() || (expected == before && !quiet(false)) ||
                cfg(AUDIO, 0x44) != Some(expected)
            { return false; }
            unsafe { aud_setup_cfg_write(selector(AUDIO, 0x44), value) };
            true
        }, |us| clock.delay_us(us));
        if !pulsed || !unchanged() || !quiet(true) || cfg(AUDIO, 0x44) != Some(before) {
            return 7;
        }
        if next != before {
            unsafe { aud_setup_cfg_write(selector(AUDIO, 0x44), next) };
        }
        return if cfg(AUDIO, 0x44) == Some(next) && unchanged() && quiet(true) {
            token << 16
        } else { 7 };
    }
    if prior.playback_held { return 7; }
    if !preflight_rollback(PREFLIGHT_CLAIMS.len()) { set_grade(1); return 7; }
    unsafe { (*PREFLIGHT.0.get()).held = None; }
    token << 16
}
