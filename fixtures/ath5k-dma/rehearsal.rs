//! Memory-only rehearsal. Its output is deliberately not a prepared-map
//! report and cannot satisfy the host start gate. No device operations.
use crate::buffers::{
    Descriptor, Error, Layout, BUFFER_CAPACITY, PAGE_BYTES, RX_DESC, RX_PAYLOAD, TX_DESC,
    TX_PAYLOAD,
};
use core::fmt::{self, Write};

const TX_LEN: usize = 64;
const SLOT_BYTES: usize = 64;

/// Descriptors are offline test patterns, not a valid transmit transaction.
/// Preserve the fixed address/length geometry but leave TX control words zero.
fn words(layout: Layout) -> [[u32; 8]; 2] {
    let base = layout.bus_base();
    [
        [0, base + RX_PAYLOAD as u32, 0, BUFFER_CAPACITY as u32, 0, 0, 0, 0],
        [0, base + TX_PAYLOAD as u32, 0, TX_LEN as u32, 0, 0, 0, 0],
    ]
}

fn pattern(offset: usize, descriptors: &[[u32; 8]; 2]) -> u8 {
    for (base, words) in [RX_DESC, TX_DESC].into_iter().zip(descriptors) {
        if let Some(i) = offset.checked_sub(base).filter(|&i| i < SLOT_BYTES) {
            return if i < 32 { words[i / 4].to_le_bytes()[i % 4] } else { 0 };
        }
    }
    if (RX_PAYLOAD..RX_PAYLOAD + BUFFER_CAPACITY).contains(&offset) {
        return 0;
    }
    if (TX_PAYLOAD..TX_PAYLOAD + BUFFER_CAPACITY).contains(&offset) {
        let i = offset - TX_PAYLOAD;
        return if i < TX_LEN { 0x5a ^ i as u8 } else { 0 };
    }
    crate::buffers::guard_byte(offset)
}

fn initialize<E>(layout: Layout, mut write: impl FnMut(usize, u8) -> Result<(), E>)
    -> Result<(), E>
{
    let descriptors = words(layout);
    for i in 0..PAGE_BYTES { write(i, pattern(i, &descriptors))?; }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckError {
    Layout(Error),
    InvalidPayload,
}

/// A memory readback observation, not a claim about hardware or page ownership.
#[derive(Debug, PartialEq, Eq)]
pub struct Snapshot {
    base: u32,
    descriptors: [Descriptor; 2],
}

fn verify(layout: Layout, mut read: impl FnMut(usize) -> Option<u8>)
    -> Result<Snapshot, CheckError>
{
    let expected = words(layout);
    let descriptors = layout.verify(&mut read, expected[1], TX_LEN).map_err(CheckError::Layout)?;
    for base in [RX_PAYLOAD, TX_PAYLOAD] {
        for offset in base..base + BUFFER_CAPACITY {
            if read(offset) != Some(pattern(offset, &expected)) {
                return Err(CheckError::InvalidPayload);
            }
        }
    }
    Ok(Snapshot { base: layout.bus_base(), descriptors })
}

impl Snapshot {
    /// Diagnostic output only. No boot/run IDs, live PCI state or whole-boot
    /// attestation; never usable as the transfer start gate's prepared map.
    /// The caller must not treat partial output or a failed sink as evidence.
    pub fn write_diagnostic(&self, mut sink: impl Write) -> fmt::Result {
        write!(sink, "DMA_MEMORY_REHEARSAL v1\nbase={:08x} bytes={}\n",
            self.base, PAGE_BYTES)?;
        for (name, d) in ["rx", "tx"].into_iter().zip(self.descriptors) {
            writeln!(sink, "{name}={:08x} next={:08x} payload={:08x} bytes={}",
                d.start, d.next, d.payload, d.length)?;
        }
        writeln!(sink, "END DMA_MEMORY_REHEARSAL")
    }
}

#[cfg(all(target_arch = "x86", target_os = "none", feature = "jemm-fixture"))]
pub mod target {
    use super::*;
    use crate::jemm_page::{self, Observation, SealedPage, WritablePage};

    #[derive(Debug)]
    pub enum Error {
        Page(jemm_page::Error),
        Snapshot(CheckError),
    }

    /// Retains a read-only view, without exposing it to transfer code.
    pub struct Rehearsal(SealedPage);

    impl Rehearsal {
        /// Initialize and seal the rehearsal page; consumes the boot's one
        /// reservation attempt. Do not use the same boot for a later transfer.
        ///
        /// # Safety
        /// All contracts of WritablePage::bind_owned_once apply. An independently
        /// authenticated boot-owner frame, exact Jemm and resident lifetime must
        /// be established externally. This function makes no PCI observations.
        pub unsafe fn prepare(owner_physical: u32) -> Result<Self, Error> {
            let mut page = unsafe { WritablePage::bind_owned_once(owner_physical) }
                .map_err(Error::Page)?;
            let layout = page.layout();
            initialize(layout, |i, byte| page.write(i, byte)).map_err(Error::Page)?;
            let (sealed, _) = page.seal(words(layout)[1], TX_LEN).map_err(Error::Page)?;
            let result = Self(sealed);
            unsafe { result.readback() }?;
            Ok(result)
        }

        /// Read a fresh coherent snapshot while the page cannot be written by
        /// an engine or other agent. Recheck translation around the snapshot.
        ///
        /// # Safety
        /// The Jemm mapping must remain valid and no other writer may access
        /// this page for the duration of all reads.
        pub unsafe fn readback(&self) -> Result<Snapshot, Error> {
            unsafe { self.observed_readback() }.map(|(snapshot, _)| snapshot)
        }

        /// # Safety
        /// Same retained mapping and exclusive no-writer contract as readback.
        pub unsafe fn observed_readback(&self) -> Result<(Snapshot, [Observation; 2]), Error> {
            let before = self.0.observe().map_err(Error::Page)?;
            let snapshot = verify(self.0.layout(), |i| self.0.read(i)).map_err(Error::Snapshot)?;
            let after = self.0.observe().map_err(Error::Page)?;
            Ok((snapshot, [before, after]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;

    const BASE: u32 = 0x104000;

    fn page() -> ([u8; PAGE_BYTES], Layout) {
        let mut image = [0xcc; PAGE_BYTES];
        let layout = Layout::new(BASE, BASE).unwrap();
        initialize(layout, |i, byte| { image[i] = byte; Ok::<(), ()>(()) }).unwrap();
        (image, layout)
    }

    #[test]
    fn emits_a_separate_framed_diagnostic() {
        let (image, layout) = page();
        let result = verify(layout, |i| image.get(i).copied()).unwrap();
        let mut line = String::new();
        result.write_diagnostic(&mut line).unwrap();
        assert_eq!(line, concat!(
            "DMA_MEMORY_REHEARSAL v1\nbase=00104000 bytes=4096\n",
            "rx=00104040 next=00000000 payload=00104100 bytes=1600\n",
            "tx=00104080 next=00000000 payload=00104800 bytes=64\n",
            "END DMA_MEMORY_REHEARSAL\n"));
    }

    #[test]
    fn rejects_changes_to_any_part_of_the_page() {
        let (original, layout) = page();
        for i in 0..PAGE_BYTES {
            let mut image = original;
            image[i] ^= 1;
            assert!(verify(layout, |j| image.get(j).copied()).is_err(), "offset {i}");
        }
    }

    #[test]
    fn rejects_short_reads_and_propagates_sink_failures() {
        let (image, layout) = page();
        for offset in [RX_DESC, TX_DESC, TX_PAYLOAD + TX_LEN, PAGE_BYTES - 1] {
            assert!(verify(layout, |j| (j != offset).then_some(image[j])).is_err());
        }
        struct Broken;
        impl Write for Broken {
            fn write_str(&mut self, _: &str) -> fmt::Result { Err(fmt::Error) }
        }
        let s = verify(layout, |i| image.get(i).copied()).unwrap();
        assert!(s.write_diagnostic(Broken).is_err());
    }

    #[test]
    fn stops_on_first_write_failure() {
        let (_, layout) = page();
        let mut writes = 0;
        assert_eq!(initialize(layout, |i, _| {
            writes += 1;
            if i == RX_DESC { Err(i) } else { Ok(()) }
        }), Err(RX_DESC));
        assert_eq!(writes, RX_DESC + 1);
    }
}
