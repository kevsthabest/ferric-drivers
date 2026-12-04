//! Decode RTL8712 firmware-to-host survey events offline. Input starts
//! at the C2H event header, not at an aggregate USB RX descriptor.
//! Layout references: Linux v6.12 rtl8712_cmd.c, rtl8712_event.h,
//! rtl8712_recv.c, rtl871x_event.h and wlan_bssdef.h.

const HEADER: usize = 8;
const BSS_HEADER: usize = 116;
const MAX_IE: usize = 768;
const MORE: u8 = 0x80;
const SURVEY: u8 = 8;
const SURVEY_DONE: u8 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    Trailing,
    BssLength,
    SsidLength,
    Bssid,
    Channel,
    DoneLength,
    Sequence,
    MissingDone,
    SurveyAfterDone,
    Discarded,
    Limit,
}

/// Identifiers and raw SSIDs may contain private data and are not logged.
#[derive(Clone, Copy)]
pub struct Bss<'a> {
    pub bssid: [u8; 6],
    pub ssid: &'a [u8],
    pub channel: u8,
    pub rssi_raw: i32,
    pub infrastructure: bool,
}

#[derive(Clone, Copy)]
pub enum Kind<'a> {
    Network(Bss<'a>),
    Done { reported_networks: u32 },
    Other { code: u8 },
}

#[derive(Clone, Copy)]
pub struct Event<'a> {
    pub sequence: u8,
    pub kind: Kind<'a>,
}

/// Explicit expected sequence; do not resynchronize silently after loss.
/// The sequence is shared by all firmware event codes, not just surveys.
pub struct Sequence(u8);

impl Sequence {
    pub fn new(first: u8) -> Result<Self, Error> {
        if first >= MORE {
            return Err(Error::Sequence);
        }
        Ok(Self(first))
    }

    pub fn accept(&mut self, event: &Event<'_>) -> Result<(), Error> {
        if self.0 != event.sequence {
            return Err(Error::Sequence);
        }
        self.0 = (self.0 + 1) & 0x7f;
        Ok(())
    }
}

/// Decode one complete C2H area. The caller must remove the RX descriptor,
/// per-packet driver info and any outer padding before using this iterator.
/// A terminal item is not yielded if its header conflicts with the remaining
/// byte count. Treat any error as an incomplete capture; don't commit results.
pub struct Events<'a> {
    pending: Option<&'a [u8]>,
}

impl<'a> Events<'a> {
    pub fn new(area: &'a [u8]) -> Self {
        Self {
            pending: Some(area),
        }
    }
}

impl<'a> Iterator for Events<'a> {
    type Item = Result<Event<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        let due = self.pending.take()?;
        let parsed = (|| {
            let h = due.get(..HEADER).ok_or(Error::Truncated)?;
            let len = usize::from(u16::from_le_bytes([h[0], h[1]]));
            let (payload, rest) = due[HEADER..]
                .split_at_checked(len)
                .ok_or(Error::Truncated)?;
            let more = h[3] & MORE != 0;
            if !more && !rest.is_empty() {
                return Err(Error::Trailing);
            }
            if more && rest.len() < HEADER {
                return Err(Error::Truncated);
            }
            let kind = match h[2] {
                SURVEY => Kind::Network(parse_bss(payload)?),
                SURVEY_DONE => {
                    let raw: [u8; 4] = payload.try_into().map_err(|_| Error::DoneLength)?;
                    Kind::Done {
                        reported_networks: u32::from_le_bytes(raw),
                    }
                }
                code => Kind::Other { code },
            };
            if more {
                self.pending = Some(rest);
            }
            Ok(Event {
                sequence: h[3] & 0x7f,
                kind,
            })
        })();
        Some(parsed)
    }
}

/// Redacted aggregate for one supplied C2H area. Nothing here proves how
/// the scan was initiated, or attests that the area came from hardware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub observed_networks: usize,
    pub reported_networks: u32,
    pub infrastructure: usize,
    /// Bit zero stands for channel 1. No BSSIDs or SSIDs are retained.
    pub channels: u16,
}

/// One survey across one or more stripped C2H areas, in capture order.
/// Any malformed area permanently invalidates the result.
pub struct Collector {
    seq: Sequence,
    observed_networks: usize,
    reported: Option<u32>,
    infrastructure: usize,
    channels: u16,
    events: u16,
    discarded: bool,
}

impl Collector {
    pub fn new(first_sequence: u8) -> Result<Self, Error> {
        Ok(Self {
            seq: Sequence::new(first_sequence)?,
            observed_networks: 0,
            reported: None,
            infrastructure: 0,
            channels: 0,
            events: 0,
            discarded: false,
        })
    }

    pub fn push_area(&mut self, area: &[u8]) -> Result<(), Error> {
        if self.discarded {
            return Err(Error::Discarded);
        }
        let result = self.consume(area);
        if result.is_err() {
            self.discarded = true;
        }
        result
    }

    fn consume(&mut self, area: &[u8]) -> Result<(), Error> {
        for event in Events::new(area) {
            let event = event?;
            if self.events >= 4096 {
                return Err(Error::Limit);
            }
            self.events += 1;
            self.seq.accept(&event)?;
            match event.kind {
                Kind::Network(bss) => {
                    if self.reported.is_some() {
                        return Err(Error::SurveyAfterDone);
                    }
                    self.observed_networks += 1;
                    self.infrastructure += usize::from(bss.infrastructure);
                    self.channels |= 1 << (bss.channel - 1);
                }
                Kind::Done { reported_networks } => {
                    if self.reported.replace(reported_networks).is_some() {
                        return Err(Error::SurveyAfterDone);
                    }
                }
                Kind::Other { .. } => {}
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Result<Summary, Error> {
        if self.discarded {
            return Err(Error::Discarded);
        }
        Ok(Summary {
            observed_networks: self.observed_networks,
            reported_networks: self.reported.ok_or(Error::MissingDone)?,
            infrastructure: self.infrastructure,
            channels: self.channels,
        })
    }
}

pub fn summarize(area: &[u8], first_sequence: u8) -> Result<Summary, Error> {
    let mut collector = Collector::new(first_sequence)?;
    collector.push_area(area)?;
    collector.finish()
}

fn parse_bss(payload: &[u8]) -> Result<Bss<'_>, Error> {
    if !(BSS_HEADER..=BSS_HEADER + MAX_IE).contains(&payload.len()) {
        return Err(Error::BssLength);
    }
    // The 32-bit, little-endian NDIS wire structure is not a Rust ABI.
    let word = |at| {
        u32::from_le_bytes([
            payload[at],
            payload[at + 1],
            payload[at + 2],
            payload[at + 3],
        ])
    };
    let ie = word(112);
    if ie > MAX_IE as u32
        || ie as usize != payload.len() - BSS_HEADER
        || word(0) != payload.len() as u32
    {
        return Err(Error::BssLength);
    }
    let ssid_len = word(12);
    if ssid_len > 32 {
        return Err(Error::SsidLength);
    }
    let mut bssid = [0; 6];
    bssid.copy_from_slice(&payload[4..10]);
    if bssid == [0; 6] || bssid[0] & 1 != 0 {
        return Err(Error::Bssid);
    }
    let channel = word(72);
    if !(1..=14).contains(&channel) {
        return Err(Error::Channel);
    }
    Ok(Bss {
        bssid,
        ssid: &payload[16..16 + ssid_len as usize],
        channel: channel as u8,
        rssi_raw: word(52) as i32,
        infrastructure: word(92) == 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(more: bool, seq: u8) -> [u8; HEADER + BSS_HEADER + 12] {
        let mut b = [0; HEADER + BSS_HEADER + 12];
        let size = (b.len() - HEADER) as u32;
        b[..2].copy_from_slice(&(size as u16).to_le_bytes());
        b[2] = SURVEY;
        b[3] = seq | if more { MORE } else { 0 };
        let p = &mut b[HEADER..];
        p[..4].copy_from_slice(&size.to_le_bytes());
        p[4..10].copy_from_slice(&[2, 1, 2, 3, 4, 5]);
        p[12] = 3;
        p[16..19].copy_from_slice(&[b'A', 0, 0xff]);
        p[52..56].copy_from_slice(&(-53_i32).to_le_bytes());
        p[72] = 6;
        p[92] = 1;
        p[112] = 12;
        b
    }

    fn done(seq: u8, count: u8) -> [u8; 12] {
        [4, 0, SURVEY_DONE, seq, 0, 0, 0, 0, count, 0, 0, 0]
    }

    fn failed(area: &[u8], expected: Error) {
        let mut stream = Events::new(area);
        assert_eq!(stream.next().and_then(Result::err), Some(expected));
        assert!(stream.next().is_none());
    }

    #[test]
    fn reads_survey_and_done_with_sequence_wrap() {
        let n = network(true, 127);
        let mut bytes = [0; HEADER + BSS_HEADER + 12 + 12];
        bytes[..n.len()].copy_from_slice(&n);
        bytes[n.len()..].copy_from_slice(&done(0, 1));
        let mut stream = Events::new(&bytes);
        let mut seq = Sequence::new(127).unwrap();
        let e = stream.next().unwrap().unwrap();
        seq.accept(&e).unwrap();
        let Kind::Network(bss) = e.kind else {
            panic!("expected network")
        };
        assert_eq!(bss.bssid, [2, 1, 2, 3, 4, 5]);
        assert_eq!(bss.ssid, &[b'A', 0, 0xff]);
        assert_eq!(bss.channel, 6);
        assert_eq!(bss.rssi_raw, -53);
        assert!(bss.infrastructure);
        let e = stream.next().unwrap().unwrap();
        seq.accept(&e).unwrap();
        assert!(matches!(
            e.kind,
            Kind::Done {
                reported_networks: 1
            }
        ));
        assert!(stream.next().is_none());
        assert_eq!(seq.accept(&e), Err(Error::Sequence));
    }

    #[test]
    fn aggregate_is_redacted_and_done_must_be_unique() {
        let n = network(true, 4);
        let mut bytes = [0; HEADER + BSS_HEADER + 12 + 12];
        bytes[..n.len()].copy_from_slice(&n);
        bytes[n.len()..].copy_from_slice(&done(5, 9));
        assert_eq!(
            summarize(&bytes, 4),
            Ok(Summary {
                observed_networks: 1,
                reported_networks: 9,
                infrastructure: 1,
                channels: 1 << 5
            })
        );
        assert_eq!(summarize(&bytes, 5), Err(Error::Sequence));
        assert_eq!(summarize(&network(false, 4), 4), Err(Error::MissingDone));
        let mut double = [0; 24];
        double[..12].copy_from_slice(&done(4 | MORE, 0));
        double[12..].copy_from_slice(&done(5, 0));
        assert_eq!(summarize(&double, 4), Err(Error::SurveyAfterDone));
    }

    #[test]
    fn accumulates_multiple_areas_but_does_not_recover_after_a_gap() {
        let mut collector = Collector::new(8).unwrap();
        collector.push_area(&network(false, 8)).unwrap();
        collector.push_area(&done(9, 1)).unwrap();
        assert_eq!(collector.finish().unwrap().observed_networks, 1);

        let mut broken = Collector::new(8).unwrap();
        broken.push_area(&network(false, 8)).unwrap();
        assert_eq!(broken.push_area(&done(10, 1)), Err(Error::Sequence));
        assert_eq!(broken.push_area(&done(9, 1)), Err(Error::Discarded));
        assert_eq!(broken.finish(), Err(Error::Discarded));

        let mut capped = Collector::new(0).unwrap();
        for i in 0..4096 {
            let event = [0, 0, 24, (i & 0x7f) as u8, 0, 0, 0, 0];
            capped.push_area(&event).unwrap();
        }
        assert_eq!(capped.push_area(&done(0, 0)), Err(Error::Limit));
    }

    #[test]
    fn rejects_every_truncation_and_forged_continuation() {
        let b = network(false, 0);
        for i in 0..b.len() {
            failed(&b[..i], Error::Truncated);
        }
        failed(&network(true, 0), Error::Truncated);
        let mut extra = [0; 13];
        extra[..12].copy_from_slice(&done(0, 0));
        failed(&extra, Error::Trailing);
        let mut short_done = done(0, 0);
        short_done[0] = 3;
        failed(&short_done[..11], Error::DoneLength);
    }

    #[test]
    fn rejects_invalid_bss_lengths_identity_and_channel() {
        for (i, v, err) in [
            (0, 0, Error::BssLength),
            (112, 13, Error::BssLength),
            (12, 33, Error::SsidLength),
            (4, 1, Error::Bssid),
            (72, 36, Error::Channel),
        ] {
            let mut b = network(false, 0);
            b[HEADER + i] = v;
            failed(&b, err);
        }
    }

    #[test]
    fn hidden_network_and_other_code_are_not_completion() {
        let mut hidden = network(false, 1);
        hidden[HEADER + 12] = 0;
        match Events::new(&hidden).next().unwrap().unwrap().kind {
            Kind::Network(bss) => assert!(bss.ssid.is_empty()),
            _ => panic!("expected hidden network"),
        }
        let b = [0, 0, 24, 2, 0, 0, 0, 0];
        assert!(matches!(
            Events::new(&b).next().unwrap().unwrap().kind,
            Kind::Other { code: 24 }
        ));
    }
}
