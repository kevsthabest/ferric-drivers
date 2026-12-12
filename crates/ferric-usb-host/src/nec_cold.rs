// SPDX-License-Identifier: GPL-2.0-only
//! SS 2000M cold transaction under existing exclusive FD0B group custody.
//! No BAR sizing writes or implicit recovery of a running controller.
use crate::{
    ehci_nec::{Layout, layout},
    ohci_admission::PciSnapshot,
};

pub const BASES: [u32; 3] = [0xf7eb_f000, 0xfe00_1000, 0xfe00_0000];
type Group = [PciSnapshot; 3];

/// Only the board adapter is allowed to issue these narrowly typed writes.
/// The caller owns all three PCI functions and both apertures throughout.
pub trait ColdIo {
    fn sample(&mut self) -> Option<Group>;
    fn platform_clear(&mut self) -> bool;
    fn power(&mut self, f: usize) -> Option<u8>;
    fn wake(&mut self, f: usize) -> bool;
    fn bar(&mut self, f: usize, value: u32);
    fn command(&mut self, f: usize, value: u16);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Refused,
    Retain,
}

#[derive(Debug)]
#[must_use]
pub struct Provision {
    initial: Group,
    pub decoded: Group,
    woke: bool,
}

fn d0(io: &mut impl ColdIo) -> bool {
    (0..3).all(|f| io.power(f) == Some(0))
}

/// Writes are bracketed by exact snapshots. A changed identity, command
/// or address invalidates the right to issue further rollback writes.
fn change(
    io: &mut impl ColdIo,
    state: &mut Group,
    f: usize,
    bar: Option<u32>,
    cmd: Option<u16>,
) -> bool {
    if !d0(io) || io.sample() != Some(*state) {
        return false;
    }
    if let Some(value) = bar {
        if state[f].command & 7 != 0 || f == 0 {
            return false;
        }
        io.bar(f, value);
        state[f].bar0 = value;
    } else if let Some(value) = cmd {
        io.command(f, value);
        state[f].command = value;
    } else {
        return false;
    }
    io.sample() == Some(*state)
}

pub fn provision(io: &mut impl ColdIo) -> Result<Provision, Failure> {
    let initial = io.sample().ok_or(Failure::Refused)?;
    if layout(initial) != Ok(Layout::Cold)
        || !io.platform_clear()
        || io.power(0) != Some(0)
        || !(1..3).all(|i| matches!(io.power(i), Some(0 | 3)))
        || io.sample() != Some(initial)
    {
        return Err(Failure::Refused);
    }
    let mut woke = false;
    for f in [1, 2] {
        if io.power(f) == Some(3) {
            if io.sample() != Some(initial)
                || !io.wake(f)
                || io.power(f) != Some(0)
                || io.sample() != Some(initial)
            {
                return Err(Failure::Retain);
            }
            woke = true;
        }
    }
    if !io.platform_clear() || !d0(io) || io.sample() != Some(initial) {
        return Err(if woke {
            Failure::Retain
        } else {
            Failure::Refused
        });
    }
    let mut decoded = initial;
    for f in [1, 2] {
        if !change(io, &mut decoded, f, Some(BASES[f]), None) {
            return Err(Failure::Retain);
        }
    }
    for f in [0, 1, 2] {
        if decoded[f].command & 2 == 0
            && !change(io, &mut decoded, f, None, Some(initial[f].command | 2))
        {
            return Err(Failure::Retain);
        }
    }
    Ok(Provision {
        initial,
        decoded,
        woke,
    })
}

impl Provision {
    /// Before HCRESET or DMA publication only. Restore decode before
    /// clearing either BAR. Never guess firmware power policy after waking.
    pub fn restore(self, io: &mut impl ColdIo) -> bool {
        let mut state = self.decoded;
        for f in [2, 1, 0] {
            if state[f].command != self.initial[f].command
                && !change(io, &mut state, f, None, Some(self.initial[f].command))
            {
                return false;
            }
        }
        for f in [2, 1] {
            if !change(io, &mut state, f, Some(0), None) {
                return false;
            }
        }
        !self.woke && io.sample() == Some(self.initial)
    }

    /// Called by the post-reset schedule validator once the queue is
    /// initialized and pinned. The OHCI functions never acquire BME.
    pub fn enable_ehci(&self, io: &mut impl ColdIo) -> bool {
        let mut group = self.decoded;
        change(io, &mut group, 2, None, Some(self.decoded[2].command | 4))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OHCI: PciSnapshot = PciSnapshot {
        id: 0x0035_1033,
        class_rev: 0x0c03_1041,
        command: 0,
        bar0: 0,
    };
    const COLD: Group = [
        PciSnapshot {
            bar0: BASES[0],
            command: 2,
            ..OHCI
        },
        OHCI,
        PciSnapshot {
            id: 0x00e0_1033,
            class_rev: 0x0c03_2002,
            ..OHCI
        },
    ];
    struct Mock {
        pci: Group,
        power: [u8; 3],
        allowed: bool,
        writes: usize,
        ignore: usize,
    }
    fn cold() -> Mock {
        Mock {
            pci: COLD,
            power: [0; 3],
            allowed: true,
            writes: 0,
            ignore: 0,
        }
    }
    impl ColdIo for Mock {
        fn sample(&mut self) -> Option<Group> {
            Some(self.pci)
        }
        fn platform_clear(&mut self) -> bool {
            self.allowed
        }
        fn power(&mut self, f: usize) -> Option<u8> {
            Some(self.power[f])
        }
        fn wake(&mut self, f: usize) -> bool {
            assert_ne!(f, 0);
            assert_eq!(self.pci[f].command & 7, 0);
            self.writes += 1;
            if self.writes != self.ignore {
                self.power[f] = 0;
            }
            true
        }
        fn bar(&mut self, f: usize, value: u32) {
            assert_ne!(f, 0);
            assert_eq!(self.pci[f].command & 7, 0);
            self.writes += 1;
            if self.writes != self.ignore {
                self.pci[f].bar0 = value;
            }
        }
        fn command(&mut self, f: usize, value: u16) {
            assert_eq!(self.pci[f].bar0, BASES[f]);
            if value & 4 != 0 {
                assert_eq!(f, 2);
            }
            self.writes += 1;
            if self.writes != self.ignore {
                self.pci[f].command = value;
            }
        }
    }
    #[test]
    fn rollback_before_reset() {
        for cmd in [0, 2, 0x102] {
            let mut m = cold();
            m.pci[0].command = cmd;
            let before = m.pci;
            let p = provision(&mut m).unwrap();
            assert_eq!(layout(m.pci), Ok(Layout::Decoded));
            assert!(p.restore(&mut m));
            assert_eq!(m.pci, before);
        }
    }
    #[test]
    fn wake_then_enable_only_ehci() {
        let mut m = cold();
        m.power = [0, 3, 3];
        let p = provision(&mut m).unwrap();
        assert_eq!(m.power, [0; 3]);
        assert_eq!(m.pci.map(|s| s.command), [2, 2, 2]);
        assert!(p.enable_ehci(&mut m));
        assert_eq!(m.pci.map(|s| s.command), [2, 2, 6]);
        assert!(!p.restore(&mut m));
    }
    #[test]
    fn reject_before_writes() {
        for i in 0..6 {
            let mut m = cold();
            match i {
                0 => m.pci[0].command = 6,
                1 => m.pci[1].bar0 = BASES[1],
                2 => m.pci[2].id = 0,
                3 => m.allowed = false,
                4 => m.power[1] = 2,
                _ => m.power[0] = 3,
            }
            assert_eq!(provision(&mut m).unwrap_err(), Failure::Refused);
            assert_eq!(m.writes, 0);
        }
    }
    #[test]
    fn retain_at_each_uncertain_transition() {
        for i in 1..=8 {
            let mut m = cold();
            m.ignore = i;
            if i <= 4 {
                assert_eq!(provision(&mut m).unwrap_err(), Failure::Retain);
            } else {
                let p = provision(&mut m).unwrap();
                assert!(!p.restore(&mut m));
            }
            assert_eq!(m.writes, i);
        }
        let mut m = cold();
        m.power[2] = 3;
        m.ignore = 1;
        assert_eq!(provision(&mut m).unwrap_err(), Failure::Retain);
        let mut m = cold();
        let p = provision(&mut m).unwrap();
        m.pci[1].class_rev ^= 1;
        assert!(!p.enable_ehci(&mut m));
        assert_eq!(m.writes, 4);
    }
}
