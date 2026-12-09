//! Socket power sequencing for a claimed, mapped ToPIC95 socket.
//! Platform adapter must guarantee the requested minimum delay or fail.
use crate::{decode_socket_state, CB_BADVCCREQ, CB_PWRCYCLE, CB_CVSTEST, CB_SC_VCC_3V};

pub trait SocketIo {
    fn state(&mut self) -> u32;
    fn control(&mut self) -> u32;
    fn set_control(&mut self, v: u32);
    fn set_reset(&mut self, asserted: bool) -> bool;
    fn mask_events(&mut self);
    fn clear_events(&mut self);
    fn disable_exca_power(&mut self);
    fn force(&mut self, v: u32);
    fn delay_ms(&mut self, ms: u32) -> bool;
    /// C4.10a: historical reset ordering only for the audited slot-zero profile.
    fn historical_unpowered_reset_order(&mut self) -> bool { false }
}
/// Reject pre-existing writable ExCA state before power sequencing clears it.
/// General-control bits 7 and 6 are voltage-sense inputs, not writable state.
pub const fn exca_baseline_safe(power:u8,general:u8,global:u8)->bool {
    power==0 && general&0x3f==0 && global==0
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error { Absent, Empty, Unsupported, Voltage, Timer, Reset, Timeout, Cleanup }
fn delay(io: &mut impl SocketIo, ms: u32) -> Result<(), Error> {
    if io.delay_ms(ms) { Ok(()) } else { Err(Error::Timer) }
}
/// Caller must stop child DMA and detach consumers before invoking this.
pub fn power_off(io: &mut impl SocketIo) -> Result<(), Error> {
    if io.state() == u32::MAX { return Err(Error::Absent); }
    let reset = io.set_reset(true);
    io.mask_events();
    io.disable_exca_power();
    io.set_control(0);
    io.clear_events();
    delay(io, 250)?;
    if !reset || io.control() != 0 { return Err(Error::Cleanup); }
    Ok(())
}
fn start(io: &mut impl SocketIo) -> Result<u32, Error> {
    if io.state() == u32::MAX || io.control() == u32::MAX { return Err(Error::Absent); }
    let was_powered = io.control() != 0;
    if io.historical_unpowered_reset_order() {
        // The integrated driver released CRST before its initial ExCA
        // power-disable writes. Only reproduce that order with Vcc/Vpp
        // already off; never release a powered card as an experiment.
        if was_powered { return Err(Error::Voltage); }
        io.mask_events();
        if !io.set_reset(false) { return Err(Error::Reset); }
        io.disable_exca_power();
        io.set_control(0);
        io.clear_events();
        if io.control()!=0 { return Err(Error::Voltage); }
    } else if was_powered {
        power_off(io)?;
        if !io.set_reset(false) { return Err(Error::Reset); }
    } else {
        if !io.set_reset(true) { return Err(Error::Reset); }
        io.mask_events();
        io.disable_exca_power();
        io.set_control(0);
        io.clear_events();
        if io.control() != 0 { return Err(Error::Voltage); }
        if !io.set_reset(false) { return Err(Error::Reset); }
    }
    let mut sensed = false;
    for _ in 0..2 {
        io.force(CB_CVSTEST);
        for _ in 0..10 {
            delay(io, 25)?;
            let s = io.state();
            if s == u32::MAX { return Err(Error::Absent); }
            let d = decode_socket_state(s);
            if !d.card_present { return Err(Error::Empty); }
            if d.supports_3v3 || d.supports_5v {
                if !d.is_cardbus || !d.supports_3v3 { return Err(Error::Unsupported); }
                sensed = true; break;
            }
        }
        if sensed { break; }
    }
    if !sensed { return Err(Error::Timeout); }
    if !io.set_reset(true) { return Err(Error::Reset); }
    io.set_control(CB_SC_VCC_3V);
    let mut stable = false;
    for _ in 0..30 {
        delay(io, 10)?;
        let s = io.state();
        if s == u32::MAX { return Err(Error::Absent); }
        let d = decode_socket_state(s);
        if !d.card_present { return Err(Error::Empty); }
        if s & CB_BADVCCREQ != 0 { return Err(Error::Voltage); }
        if s & CB_PWRCYCLE != 0 { stable = true; break; }
    }
    if !stable { return Err(Error::Timeout); }
    delay(io, 100)?;
    if !io.set_reset(false) { return Err(Error::Reset); }
    // Match integrated gate1-svc post-reset settle interval (100 ms).
    delay(io, 100)?;
    let s = io.state();
    if s == u32::MAX { return Err(Error::Absent); }
    if !decode_socket_state(s).card_present { return Err(Error::Empty); }
    // Power-good was checked before releasing reset. Here we verify the
    // selected voltage and card presence. The historical CBINIT dump
    // saved socket_state during voltage sensing, before applying power.
    let d=decode_socket_state(s);
    if s & CB_BADVCCREQ != 0 || !d.is_cardbus || !d.supports_3v3 || io.control()!=CB_SC_VCC_3V { return Err(Error::Voltage); }
    Ok(s)
}
/// On every failed startup attempt, leave power off and reset asserted.
/// Cleanup failure takes precedence; retain resources for manual recovery.
pub fn power_on(io: &mut impl SocketIo) -> Result<u32, Error> {
    match start(io) {
        Ok(s) => Ok(s),
        Err(e) => if power_off(io).is_ok() { Err(e) } else { Err(Error::Cleanup) },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CB_CBCARD, CB_3VCARD, CB_5VCARD, CB_CDETECT1};
    struct Mock { status: u32, ctrl: u32, reset: bool, fail_delay: bool, ever_powered: bool, power_status: u32, after_reset: Option<u32>, delays: [u32; 8], delay_count: usize, historical: bool, exca_reset: [bool;4], exca_count:usize }
    impl SocketIo for Mock {
        fn state(&mut self)->u32 { if self.ctrl != 0 { if !self.reset { self.after_reset.unwrap_or(self.power_status) } else {self.power_status} } else { self.status } }
        fn control(&mut self)->u32 { self.ctrl }
        fn set_control(&mut self,v:u32) { if v!=0 { assert!(self.reset); self.ever_powered=true; } self.ctrl=v; }
        fn set_reset(&mut self,v:bool)->bool { self.reset=v; true }
        fn mask_events(&mut self) {}
        fn clear_events(&mut self) {}
        fn disable_exca_power(&mut self) {self.exca_reset[self.exca_count]=self.reset;self.exca_count+=1;}
        fn historical_unpowered_reset_order(&mut self)->bool{self.historical}
        fn force(&mut self,_:u32) {}
        fn delay_ms(&mut self,ms:u32)->bool { if self.delay_count < self.delays.len() { self.delays[self.delay_count]=ms; } self.delay_count+=1; !self.fail_delay }
    }
    fn fixture()->Mock { Mock { status:CB_CBCARD|CB_3VCARD,ctrl:0,reset:false,fail_delay:false,ever_powered:false,power_status:CB_CBCARD|CB_3VCARD|CB_PWRCYCLE,after_reset:None, delays:[0;8], delay_count:0, historical:false, exca_reset:[false;4],exca_count:0 } }
    #[test]
    fn exca_baseline_accepts_only_zero_writable_controls() {
        for sense in [0,0x40,0x80,0xc0] {
            assert!(exca_baseline_safe(0,sense,0));
        }
        for bit in 0..8 {
            assert!(!exca_baseline_safe(1<<bit,0,0));
            assert!(!exca_baseline_safe(0,0,1<<bit));
        }
        for bit in 0..6 {
            assert!(!exca_baseline_safe(0,1<<bit,0));
        }
    }
    #[test]
    fn successful_cycle() {
        let mut m=fixture(); assert!(power_on(&mut m).is_ok());
        assert_eq!(m.ctrl,CB_SC_VCC_3V); assert!(!m.reset);
        power_off(&mut m).unwrap(); assert_eq!(m.ctrl,0); assert!(m.reset);
    }
    #[test]
    fn cold_boot_uses_fast_settle_sequence() {
        let mut m=fixture();
        power_on(&mut m).unwrap();
        assert_eq!(&m.delays[..m.delay_count], &[25,10,100,100]);
        power_off(&mut m).unwrap();
        assert_eq!(m.delays[4],250);
        assert!(m.reset);
        assert_eq!(m.ctrl,0);
    }
    #[test]
    fn historical_order_changes_initial_reset_only_and_keeps_cleanup(){
        let mut m=fixture();m.historical=true;m.reset=true;
        assert!(power_on(&mut m).is_ok());
        assert_eq!(m.exca_count,1);assert!(!m.exca_reset[0]);
        assert_eq!(&m.delays[..m.delay_count], &[25,10,100,100]);
        power_off(&mut m).unwrap();
        assert!(m.exca_reset[1]&&m.reset);assert_eq!(m.ctrl,0);
        let mut normal=fixture();power_on(&mut normal).unwrap();
        assert!(normal.exca_reset[0]);
    }
    #[test]
    fn historical_order_refuses_live_rail_and_powers_off(){
        let mut m=fixture();m.historical=true;m.ctrl=CB_SC_VCC_3V;m.reset=true;
        assert_eq!(power_on(&mut m),Err(Error::Voltage));
        assert!(!m.ever_powered&&m.reset);assert_eq!(m.ctrl,0);
        assert_eq!(m.exca_count,1);assert!(m.exca_reset[0]);
    }
    #[test]
    fn power_cycle_bit_can_clear_after_reset_release() {
        let mut m=fixture();m.after_reset=Some(0x30000820);
        assert_eq!(power_on(&mut m),Ok(0x30000820));
    }
    #[test]
    fn empty_or_wrong_voltage_never_powers() {
        for status in [CB_CDETECT1, CB_5VCARD, CB_CBCARD|CB_5VCARD] {
            let mut m=fixture(); m.status=status;
            assert!(power_on(&mut m).is_err()); assert!(!m.ever_powered);
        }
    }
    #[test]
    fn power_fault_and_removal_roll_back() {
        for status in [CB_BADVCCREQ, CB_CDETECT1, CB_CBCARD|CB_3VCARD] {
            let mut m=fixture(); m.power_status=status;
            assert!(power_on(&mut m).is_err()); assert_eq!(m.ctrl,0); assert!(m.reset);
        }
    }
    #[test]
    fn failed_timer_retains_cleanup_error() {
        let mut m=fixture(); m.fail_delay=true;
        assert_eq!(power_on(&mut m),Err(Error::Cleanup)); assert!(!m.ever_powered);
    }
}
