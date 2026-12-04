//! Arithmetic for conventional DOS packet callback spans. This only checks
//! geometry and the caller's supplied protected ranges, not page mappings
//! or physical DMA ownership. No raw pointers are produced or dereferenced.

const DOS_CLIENT_START: u32 = 0x500;
const CONVENTIONAL_END: u32 = 0xa0000;
const SEGMENT_LENGTH: u32 = 0x10000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinearSpan {
    base: u32,
    end: u32,
}

impl LinearSpan {
    /// End-exclusive interval. Zero and wrapped end addresses are invalid.
    pub fn new(base: u32, len: usize) -> Option<Self> {
        let len = u32::try_from(len).ok()?;
        if len == 0 {
            return None;
        }
        Some(Self {
            base,
            end: base.checked_add(len)?,
        })
    }

    pub fn base(self) -> u32 {
        self.base
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.base < other.end && other.base < self.end
    }
}

/// Use the low words saved by the DOS bridge. Do not wrap an offset across
/// its segment, trespass into IVT/BDA, or allow the video/ROM aperture.
pub fn client_span(
    segment: u16,
    offset: u16,
    len: usize,
    reserved: &[LinearSpan],
) -> Option<LinearSpan> {
    let offset = u32::from(offset);
    if u32::try_from(len).ok()?.checked_add(offset)? > SEGMENT_LENGTH {
        return None;
    }
    let span = LinearSpan::new((u32::from(segment) << 4) + offset, len)?;
    if span.base < DOS_CLIENT_START
        || span.end > CONVENTIONAL_END
        || reserved.iter().any(|r| span.overlaps(*r))
    {
        return None;
    }
    Some(span)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventional_limits_and_segment_end_are_end_exclusive() {
        assert_eq!(
            client_span(0x50, 0, 1, &[]).map(LinearSpan::base),
            Some(0x500)
        );
        assert_eq!(client_span(0x4f, 15, 1, &[]), None);
        assert_eq!(
            client_span(0x9000, 0xffff, 1, &[]).map(LinearSpan::base),
            Some(0x9ffff)
        );
        assert_eq!(client_span(0x9000, 0xffff, 2, &[]), None);
        assert_eq!(client_span(0xa000, 0, 1, &[]), None);
        assert_eq!(client_span(0x1000, 0xffff, 2, &[]), None);
        assert!(client_span(0x1000, 0, 65536, &[]).is_some());
        assert_eq!(client_span(0x1000, 0, 65537, &[]), None);
        assert_eq!(client_span(0x1000, 0, 0, &[]), None);
        assert_eq!(client_span(0x1000, 0xffff, usize::MAX, &[]), None);
    }

    #[test]
    fn ranges_exclude_partial_and_enclosing_overlap_but_not_adjacent_bytes() {
        let reserved = [
            LinearSpan::new(0x10200, 0x200).unwrap(),
            LinearSpan::new(0x11000, 0x4000).unwrap(),
        ];
        for (offset, len) in [
            (0x1ff, 2),
            (0x200, 1),
            (0x100, 0x500),
            (0x3ff, 2),
            (0x1000, 1),
            (0x4fff, 2),
        ] {
            assert_eq!(client_span(0x1000, offset, len, &reserved), None);
        }
        for (offset, len) in [(0x1ff, 1), (0x400, 1), (0x0fff, 1), (0x5000, 1)] {
            assert!(client_span(0x1000, offset, len, &reserved).is_some());
        }
        assert_eq!(LinearSpan::new(u32::MAX - 1, 4), None);
        assert_eq!(LinearSpan::new(0x10200, 0), None);
    }

    #[test]
    fn agrees_with_legacy_geometry_at_boundary_combinations() {
        let reserved = [
            LinearSpan::new(0x10000, 0x4000).unwrap(),
            LinearSpan::new(0x90000, 512).unwrap(),
        ];
        for segment in [
            0, 0x4f, 0x50, 0xfff, 0x1000, 0x13ff, 0x1400, 0x8fff, 0x9000, 0x9020, 0x9fff, 0xa000,
            0xffff,
        ] {
            for offset in [0, 1, 15, 16, 511, 512, 0xfe00, 0xffff] {
                for len in [0, 1, 2, 14, 512, 1514, 65535, 65536] {
                    let l = (u32::from(segment) << 4) + u32::from(offset);
                    let end = l + len as u32;
                    let previous = l >= 0x500
                        && len > 0
                        && usize::from(offset) + len <= 0x10000
                        && end <= 0xa0000
                        && !(l < 0x14000 && 0x10000 < end)
                        && !(l < 0x90200 && 0x90000 < end);
                    assert_eq!(
                        client_span(segment, offset, len, &reserved).is_some(),
                        previous
                    );
                }
            }
        }
    }
}
