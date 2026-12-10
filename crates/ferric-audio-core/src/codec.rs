// SPDX-License-Identifier: GPL-2.0-only
//! An opt-in, scripted M5451 rev 01 codec preparation recipe only.
//! No privileged implementation, routing, BAR assignment, DMA, or IRQ
//! enabling. A failure after the first write is not a rollback witness.

const POWER: u16 = 0x26;
const READ: u16 = 0x44;
const WRITE: u16 = 0x40;
const TIMER: u16 = 0xc8;
const BUSY: u32 = 0x8000;

use crate::PirLocation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    UnsupportedConfiguration,
    ChangedConfiguration,
    ConfigTransport,
    ResetReadback,
    RegisterUnavailable,
    CommandBusy,
    TimerStalled,
    DelayUnavailable,
    PowerNotReady,
    CodecNotIdentified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecReady {
    pub codec_id: u32,
    pub power: u16,
}

/// No implementation for native I/O or the shipped JLM exists. A future
/// caller must own both functions and their reset domain and serialize them
/// against firmware/other drivers, then retain ownership on an ambiguous
/// transport failure. `delay_us` must return after a bounded delay.
pub trait CodecIo {
    fn config(&mut self, slot: PirLocation, offset: u8) -> Option<u32>;
    fn write_config(&mut self, slot: PirLocation, offset: u8, value: u32) -> bool;
    fn read_port(&mut self, port: u16) -> Option<u32>;
    fn write_port(&mut self, port: u16, value: u32) -> bool;
    fn delay_us(&mut self, microseconds: u32) -> bool;
}

struct Device {
    audio: PirLocation,
    router: PirLocation,
    base: u16,
}

impl Device {
    fn validate(&self, io: &mut impl CodecIo) -> Result<(), CodecError> {
        let class_rev = cfg(io, self.audio, 8)?;
        if cfg(io, self.audio, 0)? != 0x5451_10b9
            || cfg(io, self.router, 0)? != 0x1533_10b9
            || class_rev >> 16 != 0x0401 || class_rev as u8 != 1
            || cfg(io, self.audio, 0x10)? != (u32::from(self.base) | 1)
            || cfg(io, self.audio, 4)? & 5 != 1 // I/O decode on, master off.
        {
            return Err(CodecError::ChangedConfiguration);
        }
        Ok(())
    }

    fn port(&self, io: &mut impl CodecIo, register: u16) -> Result<u32, CodecError> {
        io.read_port(self.base + register)
            .filter(|value| *value != u32::MAX)
            .ok_or(CodecError::RegisterUnavailable)
    }

    fn ready(&self, io: &mut impl CodecIo, register: u16) -> Result<(), CodecError> {
        for _ in 0..250 {
            if self.port(io, register)? & BUSY == 0 {
                return Ok(());
            }
            delay(io, 200)?;
        }
        // Never attempt to clear the busy bit through a speculative write.
        Err(CodecError::CommandBusy)
    }

    fn ticks(&self, io: &mut impl CodecIo) -> Result<(), CodecError> {
        let start = self.port(io, TIMER)?;
        for _ in 0..500 {
            if self.port(io, TIMER)? != start {
                return Ok(());
            }
            delay(io, 50)?;
        }
        Err(CodecError::TimerStalled)
    }

    fn command(&self, io: &mut impl CodecIo, port: u16, word: u32) -> Result<(), CodecError> {
        self.ready(io, port)?;
        self.ticks(io)?;
        if !io.write_port(self.base + port, word) {
            return Err(CodecError::RegisterUnavailable);
        }
        self.ticks(io)?;
        self.ready(io, port)
    }

    fn read(&self, io: &mut impl CodecIo, codec_reg: u16) -> Result<u16, CodecError> {
        // Primary rev01 read envelope from the integrated AC'97 encoder.
        self.command(io, READ, BUSY | u32::from(codec_reg & 0x7f))?;
        Ok((self.port(io, READ)? >> 16) as u16)
    }

    fn write(&self, io: &mut impl CodecIo, codec_reg: u16, value: u16) -> Result<(), CodecError> {
        // Primary rev01 write envelope, with the value in the high word.
        self.command(io, WRITE, BUSY | u32::from(codec_reg & 0x7f) | (u32::from(value) << 16))
    }
}

fn cfg(io: &mut impl CodecIo, slot: PirLocation, off: u8) -> Result<u32, CodecError> {
    io.config(slot, off).filter(|value| *value != u32::MAX).ok_or(CodecError::ConfigTransport)
}

fn delay(io: &mut impl CodecIo, us: u32) -> Result<(), CodecError> {
    io.delay_us(us).then_some(()).ok_or(CodecError::DelayUnavailable)
}

fn pulse(
    io: &mut impl CodecIo, slot: PirLocation, off: u8,
    initial: u32, asserted: u32, released: u32, hold_us: u32,
) -> Result<(), CodecError> {
    if initial & asserted != 0 {
        return Err(CodecError::ResetReadback);
    }
    if !io.write_config(slot, off, initial | asserted) {
        return Err(CodecError::ConfigTransport);
    }
    delay(io, hold_us)?;
    let sampled = cfg(io, slot, off)?;
    if sampled & asserted != asserted {
        return Err(CodecError::ResetReadback);
    }
    if !io.write_config(slot, off, sampled & !released) {
        return Err(CodecError::ConfigTransport);
    }
    delay(io, 5_000)?;
    if cfg(io, slot, off)? & released != 0 {
        return Err(CodecError::ResetReadback);
    }
    Ok(())
}

/// Script the existing reset/mixer sequence with stricter standalone
/// checks. Accept only the DynaBook's ALi revision 01 and an already
/// assigned aligned I/O BAR; no PCI power/command changes, broad IRQ route,
/// voice writes or controller bus-master enable are performed. Only the
/// script/model is built in tests. CodecReady does not authorize DMA.
pub fn prepare_codec(
    io: &mut impl CodecIo, audio: PirLocation, router: PirLocation, base: u16, eapd_inverted: bool,
) -> Result<CodecReady, CodecError> {
    if audio == router || audio.bus != 0 || router.bus != 0 || audio.device >= 32
        || router.device >= 32 || audio.function >= 8 || router.function >= 8
        || !(0x100..=0xfe00).contains(&base) || base & 0x00ff != 0
    {
        return Err(CodecError::UnsupportedConfiguration);
    }
    let dev = Device { audio, router, base };
    dev.validate(io)?;
    // Inspect both reset registers BEFORE the first mutation.
    let bridge = cfg(io, router, 0x7c)?;
    let controller = cfg(io, audio, 0x44)?;
    if bridge & 0x0800_0000 != 0 || controller & 0x000c_0000 != 0 {
        return Err(CodecError::ResetReadback);
    }

    pulse(io, router, 0x7c, bridge, 0x0800_0000, 0x0800_0000, 5_000)?;
    // The bridge may change controller state. Refuse drift rather than
    // applying a read/modify/write using an outdated snapshot.
    dev.validate(io)?;
    if cfg(io, audio, 0x44)? != controller {
        return Err(CodecError::ChangedConfiguration);
    }
    pulse(io, audio, 0x44, controller, 0x000c_0000, 0x0004_0000, 500)?;
    dev.validate(io)?;

    for attempt in 0..200 {
        let pwr = dev.read(io, POWER)?;
        if pwr != u16::MAX && pwr & 0xf == 0xf {
            let id1 = dev.read(io, 0x7c)?;
            let id2 = dev.read(io, 0x7e)?;
            if matches!(id1, 0 | u16::MAX) || matches!(id2, 0 | u16::MAX) {
                return Err(CodecError::CodecNotIdentified);
            }
            dev.write(io, POWER, if eapd_inverted { 0x8000 } else { 0 })?;
            delay(io, 5_000)?;
            for (reg, value) in [(0x02, 0x0606), (0x04, 0x0606), (0x06, 0x0006), (0x18, 0x0808)] {
                dev.write(io, reg, value)?;
            }
            let power = dev.read(io, POWER)?;
            if power == u16::MAX || power & 0xf != 0xf {
                return Err(CodecError::PowerNotReady);
            }
            return Ok(CodecReady { codec_id: (u32::from(id1) << 16) | u32::from(id2), power });
        }
        if attempt < 199 { delay(io, 5_000)?; }
    }
    Err(CodecError::PowerNotReady)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use self::std::{vec, vec::Vec};
    use super::*;

    const AUDIO: PirLocation = PirLocation { bus: 0, device: 6, function: 0 };
    const ROUTER: PirLocation = PirLocation { bus: 0, device: 7, function: 0 };
    const BASE: u16 = 0xc000;

    #[derive(Debug, PartialEq, Eq)]
    enum Event {
        Config(PirLocation, u8, u32),
        Port(u16, u32),
        Delay(u32),
    }

    struct Model {
        trace: Vec<Event>,
        router_reset: u32,
        audio_reset: u32,
        command: u32,
        ticker: u32,
        stalled: bool,
        busy: Option<u16>,
        response: u16,
        power: u16,
        bad_codec: bool,
        stall_after_first_write: bool,
        ignored_reset_write: bool,
        drift_after_bridge: bool,
    }

    impl Model {
        fn new() -> Self {
            Self {
                trace: vec![], router_reset: 0x0400_000a, audio_reset: 0xe200_0000,
                command: 1, ticker: 0, stalled: false, busy: None, response: 0,
                power: 0xf, bad_codec: false, stall_after_first_write: false,
                ignored_reset_write: false,
                drift_after_bridge: false,
            }
        }

        fn run(&mut self) -> Result<CodecReady, CodecError> {
            prepare_codec(self, AUDIO, ROUTER, BASE, true)
        }
    }

    impl CodecIo for Model {
        fn config(&mut self, slot: PirLocation, offset: u8) -> Option<u32> {
            match (slot, offset) {
                (AUDIO, 0) => Some(0x5451_10b9),
                (ROUTER, 0) => Some(0x1533_10b9),
                (AUDIO, 8) => Some(0x0401_0001),
                (AUDIO, 0x10) => Some(u32::from(BASE) | 1),
                (AUDIO, 4) => Some(self.command),
                (AUDIO, 0x44) => Some(self.audio_reset),
                (ROUTER, 0x7c) => Some(self.router_reset),
                _ => panic!("unexpected config read"),
            }
        }
        fn write_config(&mut self, slot: PirLocation, offset: u8, value: u32) -> bool {
            self.trace.push(Event::Config(slot, offset, value));
            match (slot, offset) {
                (AUDIO, 0x44) => self.audio_reset = value,
                (ROUTER, 0x7c) => {
                    if !self.ignored_reset_write { self.router_reset = value; }
                    if self.drift_after_bridge && value & 0x0800_0000 == 0 {
                        self.command |= 4;
                    }
                }
                _ => panic!("unexpected config write"),
            }
            true
        }
        fn read_port(&mut self, port: u16) -> Option<u32> {
            let reg = port - BASE;
            if self.busy == Some(reg) { return Some(BUSY); }
            match reg {
                READ => Some(u32::from(self.response) << 16),
                WRITE => Some(0),
                TIMER => {
                    self.ticker += u32::from(!self.stalled);
                    Some(self.ticker)
                }
                _ => panic!("unexpected port read"),
            }
        }
        fn write_port(&mut self, port: u16, value: u32) -> bool {
            let offset = port - BASE;
            self.trace.push(Event::Port(offset, value));
            if offset == READ {
                self.response = match value & 0x7f {
                    0x26 => self.power,
                    0x7c => 0x4144,
                    0x7e => if self.bad_codec { 0xffff } else { 0x5360 },
                    _ => panic!("unexpected codec read"),
                };
            } else {
                assert_eq!(offset, WRITE);
                if self.stall_after_first_write { self.stalled = true; }
            }
            true
        }
        fn delay_us(&mut self, microseconds: u32) -> bool {
            self.trace.push(Event::Delay(microseconds));
            true
        }
    }

    #[test]
    fn keeps_existing_reset_and_mixer_write_order() {
        let mut m = Model::new();
        assert_eq!(m.run(), Ok(CodecReady { codec_id: 0x4144_5360, power: 0x000f }));
        assert_eq!(m.trace, vec![
            Event::Config(ROUTER, 0x7c, 0x0c00_000a), Event::Delay(5000),
            Event::Config(ROUTER, 0x7c, 0x0400_000a), Event::Delay(5000),
            Event::Config(AUDIO, 0x44, 0xe20c_0000), Event::Delay(500),
            Event::Config(AUDIO, 0x44, 0xe208_0000), Event::Delay(5000),
            Event::Port(READ, 0x8026), Event::Port(READ, 0x807c), Event::Port(READ, 0x807e),
            Event::Port(WRITE, 0x8000_8026), Event::Delay(5000),
            Event::Port(WRITE, 0x0606_8002), Event::Port(WRITE, 0x0606_8004),
            Event::Port(WRITE, 0x0006_8006), Event::Port(WRITE, 0x0808_8018),
            Event::Port(READ, 0x8026),
        ]);
    }

    #[test]
    fn master_on_or_already_asserted_reset_performs_no_writes() {
        let mut m = Model::new();
        m.command = 5;
        assert_eq!(m.run(), Err(CodecError::ChangedConfiguration));
        assert!(m.trace.is_empty());
        m.command = 1;
        m.audio_reset |= 0x0004_0000;
        assert_eq!(m.run(), Err(CodecError::ResetReadback));
        assert!(m.trace.is_empty());
    }

    #[test]
    fn bridge_readback_or_late_master_enable_stops_before_controller_writes() {
        let mut m = Model::new();
        m.ignored_reset_write = true;
        assert_eq!(m.run(), Err(CodecError::ResetReadback));
        assert_eq!(m.trace, vec![Event::Config(ROUTER, 0x7c, 0x0c00_000a), Event::Delay(5000)]);
        let mut m = Model::new();
        m.drift_after_bridge = true;
        assert_eq!(m.run(), Err(CodecError::ChangedConfiguration));
        assert_eq!(m.trace.len(), 4);
        assert!(m.trace.iter().all(|event| !matches!(event, Event::Config(AUDIO, _, _) | Event::Port(_, _))));
    }

    #[test]
    fn busy_and_timer_timeouts_are_bounded_never_force_clear() {
        let mut m = Model::new();
        m.busy = Some(READ);
        assert_eq!(m.run(), Err(CodecError::CommandBusy));
        assert_eq!(m.trace.iter().filter(|e| **e == Event::Delay(200)).count(), 250);
        assert!(m.trace.iter().all(|event| !matches!(event, Event::Port(_, _))));
        let mut m = Model::new();
        m.stalled = true;
        assert_eq!(m.run(), Err(CodecError::TimerStalled));
        assert_eq!(m.trace.iter().filter(|e| **e == Event::Delay(50)).count(), 500);
        assert!(m.trace.iter().all(|event| !matches!(event, Event::Port(_, _))));
    }

    #[test]
    fn mutation_with_missing_completion_never_retries_or_unmutes() {
        let mut m = Model::new();
        m.stall_after_first_write = true;
        assert_eq!(m.run(), Err(CodecError::TimerStalled));
        let writes: Vec<_> = m.trace.into_iter()
            .filter(|event| matches!(event, Event::Port(WRITE, _))).collect();
        assert_eq!(writes, vec![Event::Port(WRITE, 0x8000_8026)]);
    }

    #[test]
    fn blocks_all_mixer_writes_if_codec_power_or_identity_is_unproven() {
        let mut m = Model::new();
        m.power = 0xe;
        assert_eq!(m.run(), Err(CodecError::PowerNotReady));
        assert_eq!(m.trace.iter().filter(|e| **e == Event::Port(READ, 0x8026)).count(), 200);
        assert!(m.trace.iter().all(|event| !matches!(event, Event::Port(WRITE, _))));
        let mut m = Model::new();
        m.bad_codec = true;
        assert_eq!(m.run(), Err(CodecError::CodecNotIdentified));
        assert!(m.trace.iter().all(|event| !matches!(event, Event::Port(WRITE, _))));
    }
}
