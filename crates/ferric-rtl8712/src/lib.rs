//! Offline-tested protocol and USB ownership groundwork for DWA-130 E1.
//! This crate has no controller backend, firmware uploader or DOS entry point.
#![no_std]
#![forbid(unsafe_code)]

pub mod firmware;
pub mod rx;
pub mod survey;
pub mod transport;
pub mod tx;
pub mod usb;

#[cfg(test)]
mod tx_session_tests;
