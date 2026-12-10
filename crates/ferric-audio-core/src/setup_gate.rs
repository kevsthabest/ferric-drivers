// SPDX-License-Identifier: GPL-2.0-only
//! Fail-closed claim ordering for an optional, already-configured codec owner.
//! Never establishes an IRQ route or a playback lease.

use crate::{Irq11Plan, PirLocation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub audio: PirLocation,
    pub bridge: PirLocation,
    pub base: u16,
    pub command: u16,
    pub irq_pin_line: u16,
    pub route_register: u32,
    pub d0: bool,
    pub interrupt_masked_level: bool,
    pub voice_interrupt_enable: u32,
}

impl State {
    pub fn permits_codec(self, plan: Irq11Plan) -> bool {
        self.audio.bus == 0 && self.bridge.bus == 0 && self.audio != self.bridge
            && self.audio.device < 32 && self.bridge.device < 32
            && self.audio.function < 8 && self.bridge.function < 8
            && self.base >= 0x1000 && self.base <= 0xfe00 && self.base & 255 == 0
            // I/O only; neither memory decode nor bus mastering is needed.
            && self.command & 7 == 1 && self.irq_pin_line == 0x010b
            && self.route_register == plan.replace_route(self.route_register)
            && self.d0 && self.interrupt_masked_level && self.voice_interrupt_enable == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    Pci(PirLocation),
    Io256(u16),
    Irq11,
}
pub trait Broker {
    fn register(&mut self) -> bool;
    fn claim(&mut self, claim: Claim) -> bool;
    fn release(&mut self, claim: Claim) -> bool;
    fn unregister(&mut self) -> bool;
    fn observe(&mut self) -> Option<State>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setup {
    ConfigRefused,
    BrokerRefused,
    Retained,
    CodecOnly,
}

/// The read-only delay check must pass before any claims are taken.
/// No controller mutation occurs unless all four claims succeed and the
/// complete snapshot still matches. Once the codec callback is invoked, keep
/// the resources even on an error: partial reset is not proof of a rollback.
pub fn enter<B: Broker>(
    broker: &mut B, original: State, plan: Irq11Plan,
    preflight: impl FnOnce(&mut B) -> bool, codec: impl FnOnce(&mut B) -> bool,
) -> Setup {
    if !original.permits_codec(plan) || !preflight(broker) { return Setup::ConfigRefused; }
    if !broker.register() { return Setup::BrokerRefused; }
    let claims = [
        Claim::Pci(original.audio), Claim::Pci(original.bridge),
        Claim::Io256(original.base), Claim::Irq11,
    ];
    for (i, claim) in claims.iter().copied().enumerate() {
        if !broker.claim(claim) {
            return rollback(broker, &claims[..i], Setup::BrokerRefused);
        }
    }
    if broker.observe() != Some(original) {
        return rollback(broker, &claims, Setup::ConfigRefused);
    }
    if !codec(broker) || broker.observe() != Some(original) {
        return Setup::Retained;
    }
    Setup::CodecOnly
}

fn rollback(broker: &mut impl Broker, claims: &[Claim], status: Setup) -> Setup {
    for claim in claims.iter().rev().copied() {
        if !broker.release(claim) { return Setup::Retained; }
    }
    if broker.unregister() { status } else { Setup::Retained }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use self::std::{vec, vec::Vec};
    use super::*;
    const A: PirLocation = PirLocation { bus: 0, device: 6, function: 0 };
    const R: PirLocation = PirLocation { bus: 0, device: 7, function: 0 };
    const PLAN: Irq11Plan = Irq11Plan { router_register: 0x48, shift: 8 };
    const STATE: State = State {
        audio: A, bridge: R, base: 0xc000, command: 1, irq_pin_line: 0x010b,
        route_register: 0x0000_0900, d0: true, interrupt_masked_level: true, voice_interrupt_enable: 0,
    };

    #[derive(Debug, PartialEq, Eq)]
    enum Step { Register, Take(Claim), Drop(Claim), Observe, Preflight, Codec, Unregister }
    struct Model { steps: Vec<Step>, fail: Option<Claim>, drop_ok: bool, state: State }
    impl Model {
        fn new() -> Self { Self { steps: vec![], fail: None, drop_ok: true, state: STATE } }
    }
    impl Broker for Model {
        fn register(&mut self) -> bool {
            self.steps.push(Step::Register);
            true
        }
        fn claim(&mut self, claim: Claim) -> bool {
            self.steps.push(Step::Take(claim));
            self.fail != Some(claim)
        }
        fn release(&mut self, claim: Claim) -> bool {
            self.steps.push(Step::Drop(claim));
            self.drop_ok
        }
        fn unregister(&mut self) -> bool {
            self.steps.push(Step::Unregister);
            true
        }
        fn observe(&mut self) -> Option<State> {
            self.steps.push(Step::Observe);
            Some(self.state)
        }
    }

    #[test]
    fn only_preconfigured_owned_unchanged_hardware_enters_codec() {
        let mut m = Model::new();
        assert_eq!(enter(&mut m, STATE, PLAN, |m| {
            m.steps.push(Step::Preflight);
            true
        }, |m| {
            m.steps.push(Step::Codec);
            true
        }), Setup::CodecOnly);
        assert_eq!(m.steps, vec![
            Step::Preflight, Step::Register, Step::Take(Claim::Pci(A)), Step::Take(Claim::Pci(R)),
            Step::Take(Claim::Io256(STATE.base)), Step::Take(Claim::Irq11),
            Step::Observe, Step::Codec, Step::Observe,
        ]);
    }

    #[test]
    fn unknown_irq_power_bar_or_live_master_refuse_before_claims() {
        for bad in [
            State { route_register: 0, ..STATE }, State { irq_pin_line: 0x01ff, ..STATE },
            State { command: 5, ..STATE }, State { command: 3, ..STATE },
            State { d0: false, ..STATE }, State { base: 0, ..STATE },
            State { interrupt_masked_level: false, ..STATE },
            State { voice_interrupt_enable: 1, ..STATE },
        ] {
            let mut m = Model::new();
            assert_eq!(enter(&mut m, bad, PLAN, |_| unreachable!(), |_| unreachable!()), Setup::ConfigRefused);
            assert!(m.steps.is_empty());
        }
    }

    #[test]
    fn unavailable_delay_refuses_before_claims_or_codec_writes() {
        let mut m = Model::new();
        assert_eq!(enter(&mut m, STATE, PLAN, |m| {
            m.steps.push(Step::Preflight);
            false
        }, |_| unreachable!()), Setup::ConfigRefused);
        assert_eq!(m.steps, vec![Step::Preflight]);
    }

    #[test]
    fn failed_claim_rolls_back_unmutated_resources_in_reverse_order() {
        let mut m = Model::new();
        m.fail = Some(Claim::Irq11);
        assert_eq!(enter(&mut m, STATE, PLAN, |_| true, |_| unreachable!()), Setup::BrokerRefused);
        assert_eq!(&m.steps[5..], &[
            Step::Drop(Claim::Io256(STATE.base)), Step::Drop(Claim::Pci(R)),
            Step::Drop(Claim::Pci(A)), Step::Unregister,
        ]);
        let mut m = Model::new();
        m.fail = Some(Claim::Irq11);
        m.drop_ok = false;
        assert_eq!(enter(&mut m, STATE, PLAN, |_| true, |_| unreachable!()), Setup::Retained);
        assert_eq!(&m.steps[5..], &[Step::Drop(Claim::Io256(STATE.base))]);
    }

    #[test]
    fn late_drift_before_codec_rolls_back_but_later_errors_retain_all() {
        let mut m = Model::new();
        m.state.command = 5;
        assert_eq!(enter(&mut m, STATE, PLAN, |_| true, |_| unreachable!()), Setup::ConfigRefused);
        assert_eq!(&m.steps[5..], &[
            Step::Observe, Step::Drop(Claim::Irq11), Step::Drop(Claim::Io256(STATE.base)),
            Step::Drop(Claim::Pci(R)), Step::Drop(Claim::Pci(A)), Step::Unregister,
        ]);

        for codec_ok in [true, false] {
            let mut m = Model::new();
            assert_eq!(enter(&mut m, STATE, PLAN, |_| true, |m| {
                m.steps.push(Step::Codec);
                m.state.irq_pin_line = 0x01ff;
                codec_ok
            }), Setup::Retained);
            assert!(!m.steps.iter().any(|s| matches!(s, Step::Drop(_) | Step::Unregister)));
        }
    }
}
