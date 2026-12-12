// SPDX-License-Identifier: GPL-2.0-only
//! OHCI and EHCI runtime shared by the integrated adapter and a future
//! standalone resident. The linker supplies exactly one host implementation;
//! this library installs no DOS hooks or Jemm module on its own.
#![cfg_attr(not(test), no_std)]

pub mod ehci;
pub mod ehci_admission;
pub mod ehci_bar;
pub mod ehci_nec;
pub mod nec_cold;
pub mod fat_ro;
pub mod fat_slots;
pub mod fat_units;
pub mod inventory;
pub mod ohci;
pub mod ohci_admission;
pub mod ohci_idle;
// Offline review fixture only; not linked into any DOS binary.
#[cfg(test)]
mod ohci_handoff;
pub mod ohci_nec_release;
pub mod ohci_nec_transition;
mod platform;

use platform::{inb, mouse_feed_usb, mouse_set_present, outb, pci_read32, pci_write32};
use platform::jemm_platform;

#[cfg(test)]
mod ehci_companion_qtest;

pub mod fat_write_scope;

pub mod dos_mouse;
