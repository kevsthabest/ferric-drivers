// SPDX-License-Identifier: GPL-2.0-only
//! DOS-callable offline resource rehearsal. No native adapter or runtime grant.
use ferric_audio_core::{PirLocation, cold_start::{self, ExclusiveResources, ModelIo, Outcome,
    Snapshot, Write}, setup_gate::Claim};

const AUDIO: PirLocation = PirLocation { bus: 0, device: 6, function: 0 };
const BRIDGE: PirLocation = PirLocation { bus: 0, device: 7, function: 0 };
const BASE: u16 = 0xd200; // Test memory only; never an I/O port.
const INITIAL: Snapshot = Snapshot {
    audio: AUDIO, bridge: BRIDGE, audio_id: 0x5451_10b9, bridge_id: 0x1533_10b9,
    audio_class_rev: 0x0401_0001, audio_subsystem: 0x0004_1179, bar: 1, command: 0,
    irq_pin_line: 0x01ff, route_register: 0x1234_5078, slave_mask: 0xff,
    elcr_high: 0x04, d0: true,
};
const CLAIMS: [Claim; 4] = [Claim::Pci(AUDIO), Claim::Pci(BRIDGE), Claim::Io256(BASE), Claim::Irq11];

struct Rehearsal {
    state: Snapshot,
    registered: bool,
    claims: usize,
    step: u8,
}

impl ModelIo for Rehearsal {
    fn observe(&mut self, offset: u8) -> Option<Snapshot> {
        (offset == 0x48).then_some(self.state)
    }

    fn resources_clear(&mut self, r: ExclusiveResources) -> bool {
        r.base == BASE && r.link.router_register == 0x48 && self.state.slave_mask == 0xff
    }

    fn register(&mut self) -> bool {
        if self.registered { return false; }
        self.registered = true;
        true
    }

    fn claim(&mut self, claim: Claim) -> bool {
        if !self.registered || CLAIMS.get(self.claims) != Some(&claim) { return false; }
        self.claims += 1;
        true
    }

    fn release(&mut self, claim: Claim) -> bool {
        let Some(last) = self.claims.checked_sub(1) else { return false; };
        if !self.registered || self.step != 0 || CLAIMS.get(last) != Some(&claim) { return false; }
        self.claims = last;
        true
    }

    fn unregister(&mut self) -> bool {
        if self.claims != 0 || !self.registered { return false; }
        self.registered = false;
        true
    }

    fn write(&mut self, op: Write) -> bool {
        if self.claims != CLAIMS.len() || self.state.command != 0 { return false; }
        match (self.step, op) {
            (0, Write::Bar(0xd201)) => self.state.bar = 0xd201,
            (1, Write::IrqRoute { offset: 0x48, value: 0x1234_5978 }) => {
                self.state.route_register = 0x1234_5978;
            }
            (2, Write::InterruptLine(11)) => self.state.irq_pin_line = 0x010b,
            (3, Write::ElcrHigh(0x0c)) => self.state.elcr_high = 0x0c,
            (4, Write::Command(1)) => self.state.command = 1,
            _ => return false,
        }
        self.step += 1;
        true
    }

    fn voice_interrupt_enable(&mut self, base: u16) -> Option<u32> {
        (self.step == 5 && base == BASE && self.state.command == 1).then_some(0)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aud_cold_rehearse() -> u32 {
    let mut table = [0u8; 48];
    table[..8].copy_from_slice(b"$PIR\0\x01\x30\0");
    table[9] = BRIDGE.device << 3;
    table[12..16].copy_from_slice(&0x1533_10b9u32.to_le_bytes());
    table[33] = AUDIO.device << 3;
    table[34] = 3;
    table[35..37].copy_from_slice(&0x0800u16.to_le_bytes());
    table[31] = 0u8.wrapping_sub(table.iter().copied().fold(0, u8::wrapping_add));
    let mut io = Rehearsal { state: INITIAL, registered: false, claims: 0, step: 0 };
    match cold_start::prepare(&mut io, &table, INITIAL, BASE) {
        Outcome::CodecInput(state) if io.step == 5 && state.base == BASE && state.command == 1 => 0,
        _ => 7,
    }
}
