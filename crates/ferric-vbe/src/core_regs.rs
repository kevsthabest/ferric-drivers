//! Phase 4 core register access: CRTC display start and offset,
//! the DAC (format selection and palette data), Input Status 0
//! retrace waits, and the Trident DPMS power control.
//!
//! Register semantics are taken from the two maintained reference
//! drivers for this chip family — X.Org xf86-video-trident
//! (`TRIDENTAdjustFrame`, `TRIDENTDisplayPowerManagementSet`,
//! trident_regs.h) and Linux tridentfb (`set_screen_start`,
//! `set_lwidth`) — not invented here:
//!
//! - The display start is a 20-bit value in 4-byte units: bits
//!   0-15 in CRTC 0x0D/0x0C, bit 16 in CRTC 0x1E (ModuleTest)
//!   bit 5, bits 17-19 in CRTC 0x27 (HiOrd) bits 0-2. Twenty bits
//!   of 4-byte units is the 4 MiB panning ceiling tridentfb's
//!   mode check also names.
//! - The CRTC offset (scanline pitch) is the pitch in 8-byte
//!   units: bits 0-7 in CRTC 0x13, bits 8-9 in CRTC 0x29
//!   (AddColReg) bits 4-5. The largest representable pitch is
//!   therefore 8184 bytes.
//! - DPMS: unlock via sequencer 0x0E (save, write 0xC2, restore),
//!   the power-management control at index 0x04 of the 0x83C8 /
//!   0x83C6 port pair, and graphics register 0x23; the graphics
//!   register is written before the PM control. The encodings
//!   cover on / standby / suspend / off; reduced-on has no
//!   encoding in the reference driver and is never in the mask.
//!
//! Transport follows the Phase 3 verdict (the `LegacyCursorRegs`
//! pattern generalised, as the Phase 4 design prescribes): legacy
//! I/O ports, the index port is written before every access and
//! never read. Whether these accesses land in the live,
//! MMIO-enabled state is the pending silicon question the design
//! names; this module is the designated primary route, and the
//! provider's cap bits stay clear until a silicon leg proves it.
//! Nothing in this module claims a hardware result.
use crate::trident_2d::VgaPio;
use abi::vbe_abi::{VBE_PM_OFF, VBE_PM_ON, VBE_PM_REDUCED_ON, VBE_PM_STANDBY, VBE_PM_SUSPEND};

// Legacy VGA I/O ports. These are port numbers, not MMIO offsets:
// the BAR1 mirror of the CRTC group is proven unable to read state
// back on the 8820 (PLAN.md Phase 3), so the mirror is never used
// for any register group here.
const CRTC_INDEX_PORT: u16 = 0x3D4;
const CRTC_DATA_PORT: u16 = 0x3D5;
const SEQ_INDEX_PORT: u16 = 0x3C4;
const SEQ_DATA_PORT: u16 = 0x3C5;
const GFX_INDEX_PORT: u16 = 0x3CE;
const GFX_DATA_PORT: u16 = 0x3CF;
const DAC_WRITE_INDEX_PORT: u16 = 0x3C8;
const DAC_DATA_PORT: u16 = 0x3C9;
const INPUT_STATUS_0_PORT: u16 = 0x3DA;
// Trident power-management indexed pair (not a VGA-standard port).
const PM_INDEX_PORT: u16 = 0x83C8;
const PM_DATA_PORT: u16 = 0x83C6;

const CRTC_START_HI: u8 = 0x0C;
const CRTC_START_LO: u8 = 0x0D;
const CRTC_OFFSET: u8 = 0x13;
const CRTC_MODULE_TEST: u8 = 0x1E; // display-start bit 16 lives at bit 5
const CRTC_HI_ORD: u8 = 0x27; // display-start bits 17-19 live at bits 0-2
const CRTC_ADD_COL: u8 = 0x29; // offset bits 8-9 live at bits 4-5
const SEQ_DPMS_UNLOCK: u8 = 0x0E;
const GFX_DPMS_CONTROL: u8 = 0x23;
const PM_DPMS_INDEX: u8 = 0x04;

/// Display-start granularity: the start address counts 4-byte
/// units at every packed-pixel depth the provider serves
/// (tridentfb computes the programmed value as pixels * bpp / 32,
/// which is byte offset / 4 at 8, 16 and 32 bpp alike).
pub const START_UNIT_BYTES: u32 = 4;
/// Largest display-start value the 20-bit register field holds.
pub const START_MAX_UNITS: u32 = 0x000F_FFFF;
/// CRTC offset granularity: the offset register counts 8-byte units.
pub const SCANLINE_GRANULARITY: u32 = 8;
/// Largest scanline pitch the 10-bit offset field represents.
pub const SCANLINE_MAX_BYTES: u32 = 0x3FF * SCANLINE_GRANULARITY;
/// The standard VGA DAC width every mode set resets to.
pub const DAC_RESET_BITS: u32 = 6;
/// Bound for the retrace poll: a frame at the slowest standard
/// refresh is ~25 ms and a port read is ~1 us, so 100k polls is
/// several frames of grace — long enough that a healthy display
/// always answers, short enough that a missing one fails the op
/// instead of hanging the caller.
const RETRACE_POLL_LIMIT: u32 = 100_000;

/// The register groups the Phase 4 ops program, behind one trait
/// so the provider logic runs against the silicon-model test
/// double exactly as it runs against the live ports.
pub trait CoreRegs {
    /// Program the display start, in [`START_UNIT_BYTES`] units
    /// (the caller validates the value fits [`START_MAX_UNITS`]).
    fn set_display_start(&mut self, units: u32);
    /// Program the CRTC offset register group from a value in
    /// [`SCANLINE_GRANULARITY`] units (the caller validates the
    /// pitch and derives the value).
    fn set_scanline_offset(&mut self, offset_value: u32);
    /// Poll Input Status 0 until vertical retrace begins; false
    /// when the bounded spin expires. Callers treat false as
    /// "no change was made".
    fn wait_retrace(&mut self) -> bool;
    /// The highest DAC width this route can select. Selection
    /// logic works from this ceiling: on a route whose ceiling is
    /// the reset width, the DAC is not switchable.
    fn dac_max_bits(&self) -> u32;
    /// Select a DAC width previously chosen against
    /// [`CoreRegs::dac_max_bits`].
    fn set_dac_width(&mut self, bits: u32);
    /// Load `payload_bgr.len() / 4` palette entries starting at
    /// register `first`. The payload is in spec order (Blue,
    /// Green, Red, alignment per entry); the DAC data port is fed
    /// Red, Green, Blue. Values pass through unscaled.
    fn write_palette(&mut self, first: u16, payload_bgr: &[u8]);
    /// The power states this route can encode, as a bitmask in
    /// the ABI's encoding (bit 0 standby, bit 1 suspend, bit 2
    /// off, bit 3 reduced-on). This is the route's encoding table,
    /// not a silicon claim: the provider reports it to clients
    /// only once the route is proven.
    fn power_supported_mask(&self) -> u32;
    /// Program a power state (spec encoding). The caller checks
    /// the state against [`CoreRegs::power_supported_mask`] first;
    /// a state with no encoding is never passed here.
    fn set_power_state(&mut self, state: u32);
}

/// The live route: legacy I/O ports over any [`VgaPio`]. Every
/// indexed access selects its register first and nothing reads an
/// index port back — the same discipline `LegacyCursorRegs`
/// established, for the same reason: an index readback is exactly
/// what the broken MMIO mirror could not provide, and keeping
/// this type free of index reads means the mirror can never be
/// substituted for it by accident.
pub struct LegacyCoreRegs<'a, P: VgaPio> {
    pub pio: &'a mut P,
    /// Highest DAC width this route can select. The live route's
    /// ceiling is the reset width in v1.3: no register that
    /// switches the 8820's DAC between 6 and 8 bits per primary
    /// is proven, so the honest capability is "not switchable"
    /// until the palette silicon leg answers the question the
    /// Phase 4 design names. Tests raise the ceiling to prove the
    /// provider's selection logic against a switchable route.
    pub dac_max_bits: u32,
}

impl<'a, P: VgaPio> LegacyCoreRegs<'a, P> {
    pub fn new(pio: &'a mut P) -> Self {
        Self { pio, dac_max_bits: DAC_RESET_BITS }
    }

    fn crtc_read(&mut self, index: u8) -> u8 {
        self.pio.outb(CRTC_INDEX_PORT, index);
        self.pio.inb(CRTC_DATA_PORT)
    }
    fn crtc_write(&mut self, index: u8, value: u8) {
        self.pio.outb(CRTC_INDEX_PORT, index);
        self.pio.outb(CRTC_DATA_PORT, value);
    }
    fn seq_read(&mut self, index: u8) -> u8 {
        self.pio.outb(SEQ_INDEX_PORT, index);
        self.pio.inb(SEQ_DATA_PORT)
    }
    fn seq_write(&mut self, index: u8, value: u8) {
        self.pio.outb(SEQ_INDEX_PORT, index);
        self.pio.outb(SEQ_DATA_PORT, value);
    }
    fn gfx_read(&mut self, index: u8) -> u8 {
        self.pio.outb(GFX_INDEX_PORT, index);
        self.pio.inb(GFX_DATA_PORT)
    }
    fn gfx_write(&mut self, index: u8, value: u8) {
        self.pio.outb(GFX_INDEX_PORT, index);
        self.pio.outb(GFX_DATA_PORT, value);
    }
}

impl<P: VgaPio> CoreRegs for LegacyCoreRegs<'_, P> {
    fn set_display_start(&mut self, units: u32) {
        self.crtc_write(CRTC_START_HI, (units >> 8) as u8);
        self.crtc_write(CRTC_START_LO, units as u8);
        // Extension bits are read-modify-write: both registers
        // carry unrelated fields the mode set owns, and only the
        // start-address bits may move.
        let module_test = self.crtc_read(CRTC_MODULE_TEST);
        self.crtc_write(
            CRTC_MODULE_TEST,
            (module_test & 0xDF) | ((((units >> 16) as u8) & 0x01) << 5),
        );
        let hi_ord = self.crtc_read(CRTC_HI_ORD);
        self.crtc_write(CRTC_HI_ORD, (hi_ord & 0xF8) | (((units >> 17) as u8) & 0x07));
    }

    fn set_scanline_offset(&mut self, offset_value: u32) {
        self.crtc_write(CRTC_OFFSET, offset_value as u8);
        let add_col = self.crtc_read(CRTC_ADD_COL);
        self.crtc_write(
            CRTC_ADD_COL,
            (add_col & 0xCF) | ((((offset_value >> 8) as u8) & 0x03) << 4),
        );
    }

    fn wait_retrace(&mut self) -> bool {
        for _ in 0..RETRACE_POLL_LIMIT {
            if self.pio.inb(INPUT_STATUS_0_PORT) & 0x08 != 0 {
                return true;
            }
        }
        false
    }

    fn dac_max_bits(&self) -> u32 {
        self.dac_max_bits
    }

    fn set_dac_width(&mut self, _bits: u32) {
        // Deliberately no register write: this route has no proven
        // switch mechanism (see the dac_max_bits field), so the
        // only width it can select is the reset width the hardware
        // already holds. When a switch register is proven, the
        // write lands here and the live ceiling rises with it;
        // until then, pretending a write happened would be a
        // hardware claim the evidence does not support.
    }

    fn write_palette(&mut self, first: u16, payload_bgr: &[u8]) {
        self.pio.outb(DAC_WRITE_INDEX_PORT, first as u8);
        for entry in payload_bgr.chunks_exact(4) {
            self.pio.outb(DAC_DATA_PORT, entry[2]); // Red
            self.pio.outb(DAC_DATA_PORT, entry[1]); // Green
            self.pio.outb(DAC_DATA_PORT, entry[0]); // Blue
        }
    }

    fn power_supported_mask(&self) -> u32 {
        // The reference driver's encodings cover standby, suspend
        // and off. Reduced-on has no encoding there, so it is not
        // offered: an unproven state is an unsupported state.
        0x07
    }

    fn set_power_state(&mut self, state: u32) {
        // (PM control bits, graphics control bits), from the
        // reference driver's table; both fields are the low two
        // bits of their register, read-modify-written so unrelated
        // bits survive.
        let (pm_bits, gfx_bits) = match state {
            VBE_PM_ON => (0x03, 0x00),
            VBE_PM_STANDBY => (0x02, 0x01),
            VBE_PM_SUSPEND => (0x02, 0x02),
            VBE_PM_OFF => (0x00, 0x03),
            // Reduced-on has no encoding in either reference
            // driver (named explicitly so the gap is a decision,
            // not an omission): the provider refuses such states
            // before this point, so reaching here is a programming
            // error — make no register change at all.
            VBE_PM_REDUCED_ON => return,
            _ => return,
        };
        // The sequencer unlock the reference driver performs
        // around the DPMS registers, restored on the way out.
        let saved_unlock = self.seq_read(SEQ_DPMS_UNLOCK);
        self.seq_write(SEQ_DPMS_UNLOCK, 0xC2);
        self.pio.outb(PM_INDEX_PORT, PM_DPMS_INDEX);
        let pm_current = self.pio.inb(PM_DATA_PORT);
        let gfx_current = self.gfx_read(GFX_DPMS_CONTROL);
        // Write order matches the reference driver: graphics
        // control first, then the PM control.
        self.gfx_write(GFX_DPMS_CONTROL, (gfx_current & 0xFC) | gfx_bits);
        self.pio.outb(PM_INDEX_PORT, PM_DPMS_INDEX);
        self.pio.outb(PM_DATA_PORT, (pm_current & 0xFC) | pm_bits);
        self.seq_write(SEQ_DPMS_UNLOCK, saved_unlock);
    }
}

/// Port-level model of the Phase 4 register groups, in the
/// `SiliconPio` style: each indexed group keeps its own register
/// file and selected index, every write is logged in order, CRTC
/// index-port reads are counted so tests can prove the access
/// layer never depends on them, and Input Status 0 answers from
/// the scripted `retrace` flag while counting its polls so the
/// bounded spin is itself verifiable.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub(crate) struct CoreModelPio {
        pub(crate) crtc_index: u8,
        pub(crate) crtc: [u8; 256],
        pub(crate) gfx_index: u8,
        pub(crate) gfx: [u8; 256],
        pub(crate) seq_index: u8,
        pub(crate) seq: [u8; 256],
        pub(crate) pm_index: u8,
        pub(crate) pm: [u8; 256],
        pub(crate) writes: Vec<(u16, u8)>,
        pub(crate) crtc_index_reads: core::cell::Cell<u32>,
        pub(crate) retrace: bool,
        pub(crate) retrace_polls: core::cell::Cell<u32>,
    }

    impl CoreModelPio {
        pub(crate) fn new() -> Self {
            Self {
                crtc_index: 0,
                crtc: [0; 256],
                gfx_index: 0,
                gfx: [0; 256],
                seq_index: 0,
                seq: [0; 256],
                pm_index: 0,
                pm: [0; 256],
                writes: vec![],
                crtc_index_reads: core::cell::Cell::new(0),
                retrace: false,
                retrace_polls: core::cell::Cell::new(0),
            }
        }
        /// All writes to one port, in order.
        pub(crate) fn port_writes(&self, port: u16) -> Vec<u8> {
            self.writes
                .iter()
                .filter(|&&(p, _)| p == port)
                .map(|&(_, v)| v)
                .collect()
        }
        /// Fold the CRTC port writes into (register, value) data writes.
        pub(crate) fn crtc_data_writes(&self) -> Vec<(u8, u8)> {
            let mut index = 0u8;
            let mut out = vec![];
            for &(port, val) in &self.writes {
                if port == CRTC_INDEX_PORT {
                    index = val;
                } else if port == CRTC_DATA_PORT {
                    out.push((index, val));
                }
            }
            out
        }
    }

    impl VgaPio for CoreModelPio {
        fn inb(&self, port: u16) -> u8 {
            match port {
                CRTC_INDEX_PORT => {
                    self.crtc_index_reads.set(self.crtc_index_reads.get() + 1);
                    self.crtc_index
                }
                CRTC_DATA_PORT => self.crtc[self.crtc_index as usize],
                GFX_INDEX_PORT => self.gfx_index,
                GFX_DATA_PORT => self.gfx[self.gfx_index as usize],
                SEQ_INDEX_PORT => self.seq_index,
                SEQ_DATA_PORT => self.seq[self.seq_index as usize],
                PM_INDEX_PORT => self.pm_index,
                PM_DATA_PORT => self.pm[self.pm_index as usize],
                INPUT_STATUS_0_PORT => {
                    self.retrace_polls.set(self.retrace_polls.get() + 1);
                    if self.retrace {
                        0x08
                    } else {
                        0x00
                    }
                }
                _ => 0xFF,
            }
        }
        fn outb(&mut self, port: u16, val: u8) {
            self.writes.push((port, val));
            match port {
                CRTC_INDEX_PORT => self.crtc_index = val,
                CRTC_DATA_PORT => self.crtc[self.crtc_index as usize] = val,
                GFX_INDEX_PORT => self.gfx_index = val,
                GFX_DATA_PORT => self.gfx[self.gfx_index as usize] = val,
                SEQ_INDEX_PORT => self.seq_index = val,
                SEQ_DATA_PORT => self.seq[self.seq_index as usize] = val,
                PM_INDEX_PORT => self.pm_index = val,
                PM_DATA_PORT => self.pm[self.pm_index as usize] = val,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::CoreModelPio;
    use super::*;

    fn make_regs(pio: &mut CoreModelPio) -> LegacyCoreRegs<'_, CoreModelPio> {
        LegacyCoreRegs::new(pio)
    }

    #[test]
    fn display_start_programs_the_full_20_bit_value() {
        let mut pio = CoreModelPio::new();
        // Unrelated bits set in both extension registers: only the
        // start-address bits may move.
        pio.crtc[CRTC_MODULE_TEST as usize] = 0xFF;
        pio.crtc[CRTC_HI_ORD as usize] = 0xF0;
        let mut regs = make_regs(&mut pio);
        regs.set_display_start(0xD_2345);
        assert_eq!(regs.crtc_read(CRTC_START_HI), 0x23);
        assert_eq!(regs.crtc_read(CRTC_START_LO), 0x45);
        // Bit 16 = 1 -> ModuleTest bit 5 set, everything else kept.
        assert_eq!(regs.crtc_read(CRTC_MODULE_TEST), 0xFF);
        // Bits 17-19 = 0b110 -> HiOrd low three bits, rest kept.
        assert_eq!(regs.crtc_read(CRTC_HI_ORD), 0xF6);
        // A zero start clears exactly the extension bits it owns.
        regs.set_display_start(0);
        assert_eq!(regs.crtc_read(CRTC_MODULE_TEST), 0xDF);
        assert_eq!(regs.crtc_read(CRTC_HI_ORD), 0xF0);
        assert_eq!(pio.crtc_index_reads.get(), 0);
    }

    #[test]
    fn scanline_offset_programs_both_registers() {
        let mut pio = CoreModelPio::new();
        pio.crtc[CRTC_ADD_COL as usize] = 0xFF;
        let mut regs = make_regs(&mut pio);
        regs.set_scanline_offset(0x2AB);
        assert_eq!(regs.crtc_read(CRTC_OFFSET), 0xAB);
        // Value bits 8-9 (0b10) land at AddColReg bits 4-5; the
        // rest of the register is preserved.
        assert_eq!(regs.crtc_read(CRTC_ADD_COL), 0xEF);
        assert_eq!(pio.crtc_index_reads.get(), 0);
    }

    #[test]
    fn palette_write_converts_spec_order_to_dac_order() {
        let mut pio = CoreModelPio::new();
        let mut regs = make_regs(&mut pio);
        // Two entries in spec order: Blue, Green, Red, alignment.
        let payload = [0x10, 0x20, 0x30, 0x00, 0x40, 0x50, 0x60, 0x00];
        regs.write_palette(5, &payload);
        assert_eq!(pio.port_writes(DAC_WRITE_INDEX_PORT), vec![5]);
        // The DAC receives Red, Green, Blue per entry, in order.
        assert_eq!(
            pio.port_writes(DAC_DATA_PORT),
            vec![0x30, 0x20, 0x10, 0x60, 0x50, 0x40]
        );
    }

    #[test]
    fn retrace_wait_is_bounded_and_honours_the_model() {
        let mut pio = CoreModelPio::new();
        pio.retrace = true;
        let mut regs = make_regs(&mut pio);
        assert!(regs.wait_retrace());
        assert_eq!(pio.retrace_polls.get(), 1);

        let mut pio = CoreModelPio::new();
        let mut regs = make_regs(&mut pio);
        assert!(!regs.wait_retrace());
        // The spin stopped at the bound instead of hanging.
        assert_eq!(pio.retrace_polls.get(), RETRACE_POLL_LIMIT);
    }

    #[test]
    fn power_sequence_matches_the_reference_encodings() {
        // (state, expected PM low bits, expected GFX low bits)
        let cases = [
            (VBE_PM_ON, 0x03, 0x00),
            (VBE_PM_STANDBY, 0x02, 0x01),
            (VBE_PM_SUSPEND, 0x02, 0x02),
            (VBE_PM_OFF, 0x00, 0x03),
        ];
        for (state, pm_bits, gfx_bits) in cases {
            let mut pio = CoreModelPio::new();
            pio.seq[SEQ_DPMS_UNLOCK as usize] = 0x55;
            pio.pm[PM_DPMS_INDEX as usize] = 0xFC;
            pio.gfx[GFX_DPMS_CONTROL as usize] = 0xFC;
            let mut regs = make_regs(&mut pio);
            assert_eq!(regs.power_supported_mask(), 0x07);
            regs.set_power_state(state);
            assert_eq!(pio.pm[PM_DPMS_INDEX as usize], 0xFC | pm_bits);
            assert_eq!(pio.gfx[GFX_DPMS_CONTROL as usize], 0xFC | gfx_bits);
            // The unlock register is restored on the way out.
            assert_eq!(pio.seq[SEQ_DPMS_UNLOCK as usize], 0x55);
            // Write order: the graphics data write precedes the PM
            // data write, as in the reference driver.
            let gfx_pos = pio
                .writes
                .iter()
                .position(|&(p, _)| p == GFX_DATA_PORT)
                .unwrap();
            let pm_pos = pio
                .writes
                .iter()
                .position(|&(p, _)| p == PM_DATA_PORT)
                .unwrap();
            assert!(gfx_pos < pm_pos);
        }
        // Reduced-on has no encoding: no register is touched.
        let mut pio = CoreModelPio::new();
        let mut regs = make_regs(&mut pio);
        regs.set_power_state(VBE_PM_REDUCED_ON);
        assert!(pio.writes.is_empty());
    }
}
