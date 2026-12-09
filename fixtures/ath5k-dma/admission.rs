//! Offline comparison of pinned and freshly observed pre-mastering evidence.
//! No collector, device writes, authentication, or lifetime authority.

use crate::{Id, MapDigest, buffers::PAGE_BYTES};

/// Values authenticated separately by the test coordinator. The device-side
/// collector does not choose these pins. Digests are over versioned evidence
/// defined by the eventual test order, not over this Rust struct's layout.
#[derive(Clone, Copy)]
pub struct Pins {
    pub boot: Id,
    pub run: Id,
    pub prepared_map: MapDigest,
    pub owner_receipt: MapDigest,
    pub pci_path: MapDigest,
    pub cache_policy: MapDigest,
    pub physical_page: u32,
}

#[derive(Clone, Copy)]
pub struct PageReadback {
    pub pte: u32,
    pub translated: u32,
    /// Live checks must be bracketed by stable PTE and translation readbacks.
    pub descriptors_and_guards_match: bool,
    /// Independent retained VCPI ownership, not inferred from a translation.
    pub owner_still_holds_page: bool,
}

#[derive(Clone, Copy)]
pub struct PciReadback {
    /// Identity, slot/routing, BAR/window, live endpoint SREV, sibling/off,
    /// socket and configuration footprint checked by the trusted collector.
    pub path: MapDigest,
    pub bridge_command: u16,
    pub child_command: u16,
    /// Verified on the intended endpoint; not inferred from the PCI command.
    pub engines_unstarted: bool,
    pub claims_retained: bool,
}

#[derive(Clone, Copy)]
pub struct Fresh {
    pub boot: Id,
    pub run: Id,
    pub prepared_map: MapDigest,
    pub owner_receipt: MapDigest,
    pub page: Option<PageReadback>,
    pub pci: Option<PciReadback>,
    /// Produced only from a live platform-specific effective-memory-type
    /// check. A successful map or plausible PTE alone must yield None.
    pub cache_policy: Option<MapDigest>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Denied {
    InvalidPins,
    RunIdentity,
    PreparedMap,
    PageOwner,
    PageBinding,
    PageContents,
    PciPath,
    NotQuiescent,
    CachePolicy,
}

/// Compare in the same serialized start operation as the later mastering
/// write, after the foreground confirmation. Do not persist or reuse this
/// verdict. It models admission only, not the lock, time, or exclusion that
/// the real backend must hold across capture, compare, and write.
pub fn compare(pins: &Pins, live: &Fresh) -> Result<(), Denied> {
    let page_size = PAGE_BYTES as u32;
    if pins.boot == [0; 16]
        || pins.run == [0; 16]
        || [
            pins.prepared_map,
            pins.owner_receipt,
            pins.pci_path,
            pins.cache_policy,
        ]
        .contains(&[0; 32])
        || pins.physical_page == 0
        || pins.physical_page % page_size != 0
        || pins.physical_page.checked_add(page_size - 1).is_none()
    {
        return Err(Denied::InvalidPins);
    }
    if (live.boot, live.run) != (pins.boot, pins.run) {
        return Err(Denied::RunIdentity);
    }
    if live.prepared_map != pins.prepared_map {
        return Err(Denied::PreparedMap);
    }
    let page = live.page.ok_or(Denied::PageBinding)?;
    if live.owner_receipt != pins.owner_receipt || !page.owner_still_holds_page {
        return Err(Denied::PageOwner);
    }
    // Exact v5.87 supervisor PTE shape; the processor may change only A/D.
    if page.pte & !0x60 != (pins.physical_page | 0x603) || page.translated != pins.physical_page {
        return Err(Denied::PageBinding);
    }
    if !page.descriptors_and_guards_match {
        return Err(Denied::PageContents);
    }
    let pci = live.pci.ok_or(Denied::PciPath)?;
    if pci.path != pins.pci_path {
        return Err(Denied::PciPath);
    }
    // Match the already-reviewed memory-only lane, not any command with
    // mastering cleared. Neither side may have I/O decode or other flags.
    if (pci.bridge_command, pci.child_command) != (2, 2)
        || !pci.engines_unstarted
        || !pci.claims_retained
    {
        return Err(Denied::NotQuiescent);
    }
    if live.cache_policy != Some(pins.cache_policy) {
        return Err(Denied::CachePolicy);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PINS: Pins = Pins {
        boot: [1; 16],
        run: [2; 16],
        prepared_map: [3; 32],
        owner_receipt: [4; 32],
        pci_path: [5; 32],
        cache_policy: [6; 32],
        physical_page: 0x104000,
    };
    const PAGE: PageReadback = PageReadback {
        pte: PINS.physical_page | 0x603,
        translated: PINS.physical_page,
        descriptors_and_guards_match: true,
        owner_still_holds_page: true,
    };
    const PCI: PciReadback = PciReadback {
        path: PINS.pci_path,
        bridge_command: 2,
        child_command: 2,
        engines_unstarted: true,
        claims_retained: true,
    };
    const FRESH: Fresh = Fresh {
        boot: PINS.boot,
        run: PINS.run,
        prepared_map: PINS.prepared_map,
        owner_receipt: PINS.owner_receipt,
        page: Some(PAGE),
        pci: Some(PCI),
        cache_policy: Some(PINS.cache_policy),
    };

    #[test]
    fn exact_pins_accept_only_hardware_accessed_and_dirty_variation() {
        for ad in [0, 0x20, 0x40, 0x60] {
            let page = Some(PageReadback {
                pte: PAGE.pte | ad,
                ..PAGE
            });
            assert_eq!(compare(&PINS, &Fresh { page, ..FRESH }), Ok(()));
        }
        for bit in (0..32).filter(|b| !matches!(b, 5 | 6)) {
            let page = Some(PageReadback {
                pte: PAGE.pte ^ (1 << bit),
                ..PAGE
            });
            assert_eq!(
                compare(&PINS, &Fresh { page, ..FRESH }),
                Err(Denied::PageBinding)
            );
        }
    }

    #[test]
    fn reservation_and_translation_are_independent() {
        for (page, expected) in [
            (None, Denied::PageBinding),
            (
                Some(PageReadback {
                    translated: PAGE.translated + 0x1000,
                    ..PAGE
                }),
                Denied::PageBinding,
            ),
            (
                Some(PageReadback {
                    owner_still_holds_page: false,
                    ..PAGE
                }),
                Denied::PageOwner,
            ),
            (
                Some(PageReadback {
                    descriptors_and_guards_match: false,
                    ..PAGE
                }),
                Denied::PageContents,
            ),
        ] {
            assert_eq!(compare(&PINS, &Fresh { page, ..FRESH }), Err(expected));
        }
        assert_eq!(
            compare(
                &PINS,
                &Fresh {
                    owner_receipt: [7; 32],
                    ..FRESH
                }
            ),
            Err(Denied::PageOwner)
        );
    }

    #[test]
    fn matching_map_cannot_authorize_another_boot_or_run() {
        for live in [
            Fresh {
                boot: [7; 16],
                ..FRESH
            },
            Fresh {
                run: [7; 16],
                ..FRESH
            },
        ] {
            assert_eq!(compare(&PINS, &live), Err(Denied::RunIdentity));
        }
        assert_eq!(
            compare(
                &PINS,
                &Fresh {
                    prepared_map: [7; 32],
                    ..FRESH
                }
            ),
            Err(Denied::PreparedMap)
        );
    }

    #[test]
    fn refuses_stale_path_and_each_unready_pci_condition() {
        assert_eq!(
            compare(&PINS, &Fresh { pci: None, ..FRESH }),
            Err(Denied::PciPath)
        );
        let pci = Some(PciReadback {
            path: [7; 32],
            ..PCI
        });
        assert_eq!(
            compare(&PINS, &Fresh { pci, ..FRESH }),
            Err(Denied::PciPath)
        );
        for bit in 0..16 {
            for pci in [
                PciReadback {
                    bridge_command: PCI.bridge_command ^ (1 << bit),
                    ..PCI
                },
                PciReadback {
                    child_command: PCI.child_command ^ (1 << bit),
                    ..PCI
                },
            ] {
                assert_eq!(
                    compare(
                        &PINS,
                        &Fresh {
                            pci: Some(pci),
                            ..FRESH
                        }
                    ),
                    Err(Denied::NotQuiescent)
                );
            }
        }
        for pci in [
            PciReadback {
                engines_unstarted: false,
                ..PCI
            },
            PciReadback {
                claims_retained: false,
                ..PCI
            },
        ] {
            assert_eq!(
                compare(
                    &PINS,
                    &Fresh {
                        pci: Some(pci),
                        ..FRESH
                    }
                ),
                Err(Denied::NotQuiescent)
            );
        }
    }

    #[test]
    fn matching_page_cannot_substitute_for_an_effective_memory_type_check() {
        for cache_policy in [None, Some([7; 32])] {
            assert_eq!(
                compare(
                    &PINS,
                    &Fresh {
                        cache_policy,
                        ..FRESH
                    }
                ),
                Err(Denied::CachePolicy)
            );
        }
    }

    #[test]
    fn malformed_independent_pins_are_never_accepted() {
        for pins in [
            Pins {
                boot: [0; 16],
                ..PINS
            },
            Pins {
                run: [0; 16],
                ..PINS
            },
            Pins {
                prepared_map: [0; 32],
                ..PINS
            },
            Pins {
                owner_receipt: [0; 32],
                ..PINS
            },
            Pins {
                pci_path: [0; 32],
                ..PINS
            },
            Pins {
                cache_policy: [0; 32],
                ..PINS
            },
            Pins {
                physical_page: 0,
                ..PINS
            },
            Pins {
                physical_page: 1,
                ..PINS
            },
        ] {
            assert_eq!(compare(&pins, &FRESH), Err(Denied::InvalidPins));
        }
    }
}
