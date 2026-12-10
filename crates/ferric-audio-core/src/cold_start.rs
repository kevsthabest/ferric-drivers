// SPDX-License-Identifier: GPL-2.0-only
//! Ordered resource setup for the unassigned Toshiba M5451. The transport
//! must prove exclusive live resources; this module grants no playback.
use crate::{Irq11Plan, PirLocation, setup_gate::{Claim, State}, irq11_plan};

const AUDIO: PirLocation = PirLocation { bus: 0, device: 6, function: 0 };
const IRQ11_BIT: u8 = 0x08;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub audio: PirLocation,
    pub bridge: PirLocation,
    pub audio_id: u32,
    pub bridge_id: u32,
    pub audio_class_rev: u32,
    pub audio_subsystem: u32,
    pub bar: u32,
    pub command: u16,
    pub irq_pin_line: u16,
    pub route_register: u32,
    pub slave_mask: u8,
    pub elcr_high: u8,
    pub d0: bool,
}

impl Snapshot {
    pub fn admits(self, plan: Irq11Plan) -> bool {
        let select = self.route_register >> plan.shift & 15;
        self.audio == AUDIO && self.bridge.bus == 0 && self.bridge != AUDIO
            && self.audio_id == 0x5451_10b9 && self.bridge_id == 0x1533_10b9
            && self.audio_class_rev == 0x0401_0001 && self.audio_subsystem == 0x0004_1179
            && self.bar == 1 && self.command == 0 && self.irq_pin_line == 0x01ff
            && self.d0 && self.slave_mask & IRQ11_BIT != 0
            // No stealing an enabled PIRQ. Accept the known disabled selector
            // or IRQ11 itself; live exclusivity must still be established.
            && matches!(select, 0 | 9)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    Bar(u32),
    IrqRoute { offset: u8, value: u32 },
    InterruptLine(u8),
    ElcrHigh(u8),
    Command(u16),
}

/// Exact bus operations permitted by the standalone native transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusWrite {
    Pci32(PirLocation, u8, u32),
    Pci16(PirLocation, u8, u16),
    Pci8(PirLocation, u8, u8),
    Port8(u16, u8),
}

impl Write {
    pub fn resolve(self, before: Snapshot, resources: ExclusiveResources) -> Option<BusWrite> {
        let plan = resources.link;
        let base = resources.base;
        if before.audio != AUDIO || before.bridge.bus != 0 || before.bridge == AUDIO
            || before.bridge.device >= 32 || before.bridge.function >= 8
            || before.audio_id != 0x5451_10b9 || before.bridge_id != 0x1533_10b9
            || before.audio_class_rev != 0x0401_0001 || before.audio_subsystem != 0x0004_1179
            || before.command != 0 || before.slave_mask & IRQ11_BIT == 0
            || !before.d0 || !(0x1000..=0xfe00).contains(&base) || base & 0xff != 0
            || !matches!(plan.router_register, 0x48 | 0x4c)
            || plan.shift > 28 || plan.shift % 4 != 0
        { return None; }
        match self {
            Write::Bar(value) if before.bar == 1 && before.irq_pin_line == 0x01ff
                && value == (u32::from(base) | 1) =>
                Some(BusWrite::Pci32(before.audio, 0x10, value)),
            Write::IrqRoute { offset, value } if offset == plan.router_register
                && before.bar == (u32::from(base) | 1) && before.irq_pin_line == 0x01ff
                && value == plan.replace_route(before.route_register) =>
                Some(BusWrite::Pci32(before.bridge, offset, value)),
            Write::InterruptLine(11) if before.irq_pin_line == 0x01ff
                && before.bar == (u32::from(base) | 1)
                && plan.replace_route(before.route_register) == before.route_register =>
                Some(BusWrite::Pci8(before.audio, 0x3c, 11)),
            Write::ElcrHigh(value) if before.bar == (u32::from(base) | 1)
                && before.irq_pin_line == 0x010b
                && plan.replace_route(before.route_register) == before.route_register
                && value == (before.elcr_high | IRQ11_BIT) =>
                Some(BusWrite::Port8(0x4d1, value)),
            Write::Command(1) if before.bar == (u32::from(base) | 1)
                && before.irq_pin_line == 0x010b
                && plan.replace_route(before.route_register) == before.route_register
                && before.elcr_high & IRQ11_BIT != 0 =>
                Some(BusWrite::Pci16(before.audio, 4, 1)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExclusiveResources {
    pub base: u16,
    pub link: Irq11Plan,
}

/// A prospective transport must serialize all operations and establish the
/// unique live audio/router pair independently. Typed writes may touch only
/// the documented register/width on the named function (PCI command and
/// interrupt line writes must not replay adjacent status or pin bytes).
pub trait ModelIo {
    fn observe(&mut self, route_offset: u8) -> Option<Snapshot>;
    /// Evidence independent of FD07: the full 256-byte I/O range has no
    /// peer decode, the routed PIRQ has no other consumer, and no other
    /// source owns or is pending on IRQ11. A PCI BAR list or a successful
    /// broker claim alone does not prove these facts.
    fn resources_clear(&mut self, resources: ExclusiveResources) -> bool;
    fn register(&mut self) -> bool;
    fn claim(&mut self, claim: Claim) -> bool;
    fn release(&mut self, claim: Claim) -> bool;
    fn unregister(&mut self) -> bool;
    fn write(&mut self, op: Write) -> bool;
    fn voice_interrupt_enable(&mut self, base: u16) -> Option<u32>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Refused,
    BrokerRefused,
    // Any uncertain write or rollback retains all still-held resources. No
    // replay or best-guess restoration is permitted.
    Retained,
    /// Resources held at the codec entry point. Not a codec result, DMA
    /// admission, IRQ permission or VSBHDA playback grant.
    CodecInput(State),
}

fn rollback(io: &mut impl ModelIo, claims: &[Claim], outcome: Outcome) -> Outcome {
    for claim in claims.iter().rev().copied() {
        if !io.release(claim) { return Outcome::Retained; }
    }
    if io.unregister() { outcome } else { Outcome::Retained }
}

/// Build and execute the exact transaction against an offline model. The
/// I/O address must be supplied with live evidence; there is no fallback.
pub fn prepare(
    io: &mut impl ModelIo, bios_f: &[u8], original: Snapshot, base: u16,
) -> Outcome {
    if !(0x1000..=0xfe00).contains(&base) || base & 0xff != 0 {
        return Outcome::Refused;
    }
    let Ok(route) = irq11_plan(bios_f, original.bridge, original.audio, 1) else {
        return Outcome::Refused;
    };
    let resources = ExclusiveResources { base, link: route };
    let offset = route.router_register;
    if !original.admits(route) || io.observe(offset) != Some(original)
        || !io.resources_clear(resources)
    { return Outcome::Refused; }
    if !io.register() { return Outcome::BrokerRefused; }

    let claims = [Claim::Pci(original.audio), Claim::Pci(original.bridge),
        Claim::Io256(base), Claim::Irq11];
    for (i, claim) in claims.iter().copied().enumerate() {
        if !io.claim(claim) { return rollback(io, &claims[..i], Outcome::BrokerRefused); }
    }

    let ops = [
        Write::Bar(u32::from(base) | 1),
        Write::IrqRoute { offset, value: route.replace_route(original.route_register) },
        Write::InterruptLine(11),
        Write::ElcrHigh(original.elcr_high | IRQ11_BIT),
        Write::Command(1), // I/O decode only; never enable PCI bus mastering.
    ];
    let mut expected = original;
    let mut wrote = false;
    for op in ops {
        if !io.resources_clear(resources) || io.observe(offset) != Some(expected) {
            return if wrote { Outcome::Retained }
                else { rollback(io, &claims, Outcome::Refused) };
        }
        let prior = expected;
        apply(&mut expected, op);
        if expected == prior { continue; }
        wrote = true;
        if !io.write(op) || io.observe(offset) != Some(expected) {
            return Outcome::Retained;
        }
    }
    if !io.resources_clear(resources) || io.observe(offset) != Some(expected)
        || io.voice_interrupt_enable(base) != Some(0)
        || io.observe(offset) != Some(expected)
    { return Outcome::Retained; }
    let state = State {
        audio: expected.audio, bridge: expected.bridge, base, command: expected.command,
        irq_pin_line: expected.irq_pin_line, route_register: expected.route_register,
        d0: expected.d0,
        interrupt_masked_level: expected.slave_mask & expected.elcr_high & IRQ11_BIT != 0,
        voice_interrupt_enable: 0,
    };
    if !state.permits_codec(route) { return Outcome::Retained; }
    Outcome::CodecInput(state)
}

fn apply(state: &mut Snapshot, op: Write) {
    match op {
        Write::Bar(bar) => state.bar = bar,
        Write::IrqRoute { value, .. } => state.route_register = value,
        Write::InterruptLine(line) => state.irq_pin_line = state.irq_pin_line & 0xff00 | u16::from(line),
        Write::ElcrHigh(value) => state.elcr_high = value,
        Write::Command(value) => state.command = value,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use self::std::{vec, vec::Vec};
    use super::*;

    const BASE: u16 = 0xd200; // Synthetic, never a device address recommendation.
    const BRIDGE: PirLocation = PirLocation { bus: 0, device: 7, function: 0 };
    const COLD: Snapshot = Snapshot {
        audio: AUDIO, bridge: BRIDGE, audio_id: 0x5451_10b9, bridge_id: 0x1533_10b9,
        audio_class_rev: 0x0401_0001, audio_subsystem: 0x0004_1179, bar: 1, command: 0,
        irq_pin_line: 0x01ff, route_register: 0x1234_5078, slave_mask: 0xff,
        elcr_high: 0x04, d0: true,
    };
    const CLAIMS: [Claim; 4] = [Claim::Pci(AUDIO), Claim::Pci(BRIDGE), Claim::Io256(BASE), Claim::Irq11];
    const WRITES: [Write; 5] = [
        Write::Bar(0xd201), Write::IrqRoute { offset: 0x48, value: 0x1234_5978 },
        Write::InterruptLine(11), Write::ElcrHigh(0x0c), Write::Command(1),
    ];
    #[derive(Debug, PartialEq, Eq)]
    enum Event { Register, Claim(Claim), Release(Claim), Unregister, Write(Write), Voice }
    struct Model {
        state: Snapshot, events: Vec<Event>, written: usize, fail_write: usize,
        ignore_write: usize, refuse_claim: Option<Claim>, clear_checks: usize, conflict_at: usize,
        fail_release: bool, voice: Option<u32>,
    }
    impl Model {
        fn new() -> Self {
            Self { state: COLD, events: vec![], written: 0, fail_write: 0,
                ignore_write: 0, refuse_claim: None, clear_checks: 0, conflict_at: 0,
                fail_release: false, voice: Some(0) }
        }
        fn attempt(&mut self) -> Outcome { prepare(self, &pir(), COLD, BASE) }
    }
    impl ModelIo for Model {
        fn observe(&mut self, offset: u8) -> Option<Snapshot> {
            assert_eq!(offset, 0x48);
            Some(self.state)
        }
        fn resources_clear(&mut self, r: ExclusiveResources) -> bool {
            assert_eq!(r, ExclusiveResources { base: BASE,
                link: Irq11Plan { router_register: 0x48, shift: 8 } });
            self.clear_checks += 1;
            self.clear_checks != self.conflict_at
        }
        fn register(&mut self) -> bool { self.events.push(Event::Register); true }
        fn claim(&mut self, claim: Claim) -> bool {
            self.events.push(Event::Claim(claim)); self.refuse_claim != Some(claim)
        }
        fn release(&mut self, claim: Claim) -> bool {
            self.events.push(Event::Release(claim)); !self.fail_release
        }
        fn unregister(&mut self) -> bool { self.events.push(Event::Unregister); true }
        fn write(&mut self, op: Write) -> bool {
            assert_eq!(self.state.command, 0);
            assert_ne!(self.state.slave_mask & IRQ11_BIT, 0);
            self.events.push(Event::Write(op));
            self.written += 1;
            if self.written != self.ignore_write { apply(&mut self.state, op); }
            self.written != self.fail_write
        }
        fn voice_interrupt_enable(&mut self, base: u16) -> Option<u32> {
            assert_eq!(base, BASE);
            assert_eq!(self.state.command, 1);
            self.events.push(Event::Voice); self.voice
        }
    }
    fn pir() -> [u8; 48] {
        let mut table = [0u8; 48];
        table[..8].copy_from_slice(b"$PIR\0\x01\x30\0");
        table[9] = BRIDGE.device << 3;
        table[12..16].copy_from_slice(&0x1533_10b9u32.to_le_bytes());
        table[33] = AUDIO.device << 3;
        table[34] = 3;
        table[35..37].copy_from_slice(&0x0800u16.to_le_bytes());
        table[31] = 0u8.wrapping_sub(table.iter().copied().fold(0, u8::wrapping_add));
        table
    }
    #[test]
    fn transport_uses_byte_irq_word_command_and_refuses_out_of_order_decode() {
        let resources = ExclusiveResources {
            base: BASE, link: Irq11Plan { router_register: 0x48, shift: 8 },
        };
        let mut state = COLD;
        let expected = [
            BusWrite::Pci32(AUDIO, 0x10, 0xd201),
            BusWrite::Pci32(BRIDGE, 0x48, 0x1234_5978),
            BusWrite::Pci8(AUDIO, 0x3c, 11),
            BusWrite::Port8(0x4d1, 0x0c),
            BusWrite::Pci16(AUDIO, 4, 1),
        ];
        assert_eq!(Write::Command(1).resolve(state, resources), None);
        assert_eq!(Write::Command(5).resolve(state, resources), None);
        assert_eq!(Write::IrqRoute { offset: 0x4c, value: 0x1234_5978 }
            .resolve(state, resources), None);
        for (op, bus) in WRITES.into_iter().zip(expected) {
            assert_eq!(op.resolve(state, resources), Some(bus));
            apply(&mut state, op);
        }
    }

    #[test]
    fn modeled_cold_boot_only_produces_codec_input() {
        let mut m = Model::new();
        let Outcome::CodecInput(state) = m.attempt() else { panic!("missing codec input") };
        assert_eq!((state.base, state.command, state.irq_pin_line), (BASE, 1, 0x010b));
        assert_eq!(m.state.slave_mask, COLD.slave_mask);
        assert_eq!(m.events[..5], [
            Event::Register, Event::Claim(CLAIMS[0]), Event::Claim(CLAIMS[1]),
            Event::Claim(CLAIMS[2]), Event::Claim(CLAIMS[3])
        ]);
        assert_eq!(m.events[5..10], WRITES.map(Event::Write));
        assert_eq!(m.events[10..], [Event::Voice]);
    }
    #[test]
    fn wrong_hardware_unproven_power_live_route_and_invalid_window_refuse_first() {
        for bad in [
            Snapshot { audio_subsystem: 1, ..COLD }, Snapshot { bar: 0xed01, ..COLD },
            Snapshot { command: 4, ..COLD }, Snapshot { d0: false, ..COLD },
            Snapshot { slave_mask: 0xf7, ..COLD }, Snapshot { irq_pin_line: 0x02ff, ..COLD },
            Snapshot { route_register: 0x1234_5378, ..COLD },
        ] {
            let mut m = Model::new();
            m.state = bad;
            assert_eq!(prepare(&mut m, &pir(), bad, BASE), Outcome::Refused);
            assert!(m.events.is_empty());
        }
        let mut m = Model::new();
        assert_eq!(prepare(&mut m, &pir(), COLD, BASE + 1), Outcome::Refused);
        assert_eq!(prepare(&mut m, &[0; 48], COLD, BASE), Outcome::Refused);
        assert!(m.events.is_empty());
    }
    #[test]
    fn claim_failure_releases_only_what_it_owned_in_reverse() {
        let mut m = Model::new();
        m.refuse_claim = Some(Claim::Irq11);
        assert_eq!(m.attempt(), Outcome::BrokerRefused);
        assert_eq!(m.events[5..], [Event::Release(CLAIMS[2]), Event::Release(CLAIMS[1]),
            Event::Release(CLAIMS[0]), Event::Unregister]);
        assert_eq!(m.written, 0);
    }
    #[test]
    fn conflict_before_first_write_rolls_back_afterwards_retains() {
        for i in 1..=7 {
            let mut m = Model::new();
            m.conflict_at = i;
            assert_eq!(m.attempt(), if i <= 2 { Outcome::Refused } else { Outcome::Retained });
            if i == 2 {
                assert_eq!(m.events[5..], [Event::Release(CLAIMS[3]), Event::Release(CLAIMS[2]),
                    Event::Release(CLAIMS[1]), Event::Release(CLAIMS[0]), Event::Unregister]);
            } else {
                assert!(!m.events.iter().any(|e| matches!(e, Event::Release(_) | Event::Unregister)));
            }
        }
        let mut m = Model::new();
        m.conflict_at = 2;
        m.fail_release = true;
        assert_eq!(m.attempt(), Outcome::Retained);
        assert_eq!(m.written, 0);
    }
    #[test]
    fn every_write_failure_or_bad_readback_stops_without_rollback() {
        for i in 1..=5 {
            for bad_readback in [false, true] {
                let mut m = Model::new();
                if bad_readback { m.ignore_write = i; } else { m.fail_write = i; }
                assert_eq!(m.attempt(), Outcome::Retained);
                assert_eq!(m.events.len(), 5 + i);
            }
        }
    }
    #[test]
    fn unknown_or_live_voice_interrupt_cannot_reach_codec() {
        for voice in [None, Some(1), Some(u32::MAX)] {
            let mut m = Model::new();
            m.voice = voice;
            assert_eq!(m.attempt(), Outcome::Retained);
            assert_eq!(m.events.last(), Some(&Event::Voice));
        }
    }
}
