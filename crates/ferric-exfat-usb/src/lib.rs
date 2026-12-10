// SPDX-License-Identifier: GPL-2.0-only
//! Standalone read-only exFAT DOS redirector; only the exFAT parser is
//! compiled. There is no dependency on the writable EXFAT.JLM crate.
#![cfg_attr(not(test), no_std)]

use abi::fs_abi::{BlkDevInfo, blk_abi_compatible};
#[path = "../../ferric-exfat/src/exfat_ro.rs"]
pub mod exfat_ro;
mod dos_backend;
#[path = "../../ferric-ntfs/src/redir.rs"]
mod redir;

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }

#[cfg(not(test))]
unsafe extern "C" {
    fn blk_abi_version() -> u32;
    fn blk_dev_info(out_lin: u32) -> u32;
    fn blk_read_sec(lba: u32, dst_lin: u32) -> u32;
}

#[cfg(test)]
unsafe fn blk_abi_version() -> u32 { abi::fs_abi::FERRIC_BLK_ABI_VERSION }
#[cfg(test)]
unsafe fn blk_dev_info(_: u32) -> u32 { 0 }
#[cfg(test)]
unsafe fn blk_read_sec(_: u32, _: u32) -> u32 { 0 }

// Shared assembly transport entry. Only the three read-only services
// are linked against NECBLK (FD0C); no native output service is imported.
#[unsafe(no_mangle)]
pub extern "C" fn ntfs_jlm_init() -> u32 {
    u32::from(blk_abi_compatible(unsafe { blk_abi_version() }, 1, 0))
}

fn read_sector(lba: u32, sector: &mut [u8; 512]) -> bool {
    unsafe { blk_read_sec(lba, sector.as_mut_ptr() as u32) == 1 }
}

#[cfg(all(feature = "qemu-create-fixture", not(test)))]
unsafe extern "C" {
    fn blk_exfat_commit(src: u32, len: u32, name: u32) -> u32;
}
#[cfg(feature = "qemu-create-fixture")]
fn commit_fixture(input: &[u8], name: &[u8; 12], slot: u8) -> bool {
    #[cfg(not(test))]
    { {
        let key = input.len() as u32 | if cfg!(feature = "native-exfat-candidate") { u32::from(slot) << 16 } else { 0 };
        unsafe { blk_exfat_commit(input.as_ptr() as u32, key, name.as_ptr() as u32) == 1 }
    } }
    #[cfg(test)]
    { let _ = (input, name, slot); false }
}
