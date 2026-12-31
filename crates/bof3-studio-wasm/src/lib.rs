//! Pure-Rust binary codec core for client-side Web Worker inspection of BOF3 EMI archives
//! and PlayStation audio/container headers.
//!
//! Compiles with zero JS glue to `wasm32-unknown-unknown` and is unit-tested natively on x86_64.

#![cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))]

use bof3_emi::Archive;

/// Compact summary of a parsed EMI archive table of contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmiEntrySummary {
    pub index: u32,
    pub kind: u32,
    pub size_bytes: u32,
    pub ram_ptr: u32,
    pub sector_offset: u64,
}

/// Summary of an EMI container parsed directly from a byte slice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmiSummary {
    pub entry_count: u32,
    pub total_payload_bytes: u64,
    pub entries: Vec<EmiEntrySummary>,
}

/// Parses an EMI container header and table of contents from raw bytes.
pub fn inspect_emi_bytes(bytes: &[u8]) -> Result<EmiSummary, &'static str> {
    let archive = Archive::parse(bytes).map_err(|_| "invalid EMI archive header or table")?;
    let mut entries = Vec::with_capacity(archive.entries().len());
    let mut total_payload_bytes = 0u64;
    for (idx, entry) in archive.entries().iter().enumerate() {
        total_payload_bytes = total_payload_bytes.saturating_add(u64::from(entry.size));
        entries.push(EmiEntrySummary { index: idx as u32, kind: u32::from(entry.file_type), size_bytes: entry.size, ram_ptr: entry.ram_ptr, sector_offset: entry.offset });
    }
    Ok(EmiSummary { entry_count: entries.len() as u32, total_payload_bytes, entries })
}

/// Lightweight container magic classifier for client-side local disc inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ContainerMagic {
    Unknown = 0,
    Emi = 1,
    VabHeader = 2,
    SepSequence = 3,
    ZipOrPk4 = 4,
    Png = 5,
    RiffWave = 6,
}

/// Classifies a binary buffer by its container header magic bytes.
pub fn classify_container_magic(bytes: &[u8]) -> ContainerMagic {
    if bytes.len() >= 16 && &bytes[8..16] == b"MATH_TBL" {
        ContainerMagic::Emi
    } else if bytes.starts_with(b"pBAV") || bytes.starts_with(b"VABp") {
        ContainerMagic::VabHeader
    } else if bytes.starts_with(b"pQES") {
        ContainerMagic::SepSequence
    } else if bytes.starts_with(b"PK\x03\x04") {
        ContainerMagic::ZipOrPk4
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ContainerMagic::Png
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        ContainerMagic::RiffWave
    } else {
        ContainerMagic::Unknown
    }
}

/// Parses a PlayStation VAB header (`pBAV`) and returns `(program_count, tone_count, vag_count)`.
pub fn inspect_vab_header(bytes: &[u8]) -> Result<(u16, u16, u16), &'static str> {
    let bank = psx_formats::vab::Bank::parse(bytes, &[]).map_err(|_| "invalid VAB header")?;
    Ok((bank.program_count, bank.tone_count, bank.vag_count))
}

#[cfg(target_arch = "wasm32")]
mod wasm_abi {
    use super::{classify_container_magic, inspect_emi_bytes};
    use core::alloc::Layout;
    use std::alloc::{alloc, dealloc};

    #[unsafe(no_mangle)]
    pub extern "C" fn bof3_wasm_alloc(len: usize) -> *mut u8 {
        if len == 0 {
            return core::ptr::null_mut();
        }
        let Ok(layout) = Layout::from_size_align(len, 8) else {
            return core::ptr::null_mut();
        };
        // SAFETY: layout has non-zero size and power-of-two alignment 8.
        unsafe { alloc(layout) }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn bof3_wasm_dealloc(ptr: *mut u8, len: usize) {
        if ptr.is_null() || len == 0 {
            return;
        }
        if let Ok(layout) = Layout::from_size_align(len, 8) {
            // SAFETY: pointer and length match a prior `bof3_wasm_alloc` call.
            unsafe { dealloc(ptr, layout) };
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn bof3_wasm_classify_magic(ptr: *const u8, len: usize) -> u32 {
        if ptr.is_null() || len == 0 {
            return 0;
        }
        // SAFETY: caller passes a valid linear-memory slice allocated via `bof3_wasm_alloc`.
        let slice = unsafe { core::slice::from_raw_parts(ptr, len) };
        classify_container_magic(slice) as u32
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn bof3_wasm_inspect_emi_count(ptr: *const u8, len: usize) -> i32 {
        if ptr.is_null() || len == 0 {
            return -1;
        }
        // SAFETY: caller passes a valid linear-memory slice allocated via `bof3_wasm_alloc`.
        let slice = unsafe { core::slice::from_raw_parts(ptr, len) };
        match inspect_emi_bytes(slice) {
            Ok(summary) => summary.entry_count as i32,
            Err(_) => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_emi(payload: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; 2048 + 2048];
        buf[0..4].copy_from_slice(&1u32.to_le_bytes());
        buf[8..16].copy_from_slice(b"MATH_TBL");
        // Entry 0 TOC at offset 16 (16 bytes): size, ram_ptr, first4, file_type (u16).
        buf[16..20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        buf[20..24].copy_from_slice(&0x8001_0000u32.to_le_bytes());
        buf[24..28].copy_from_slice(&0u32.to_le_bytes());
        buf[28..30].copy_from_slice(&0u16.to_le_bytes());
        buf[2048..2048 + payload.len()].copy_from_slice(payload);
        buf
    }

    #[test]
    fn classifies_known_container_magics() {
        assert_eq!(classify_container_magic(b"VABp\x07\x00\x00\x00"), ContainerMagic::VabHeader);
        assert_eq!(classify_container_magic(b"pQES\x00\x00\x00\x01"), ContainerMagic::SepSequence);
        assert_eq!(classify_container_magic(b"PK\x03\x04test"), ContainerMagic::ZipOrPk4);
        assert_eq!(classify_container_magic(b"\x89PNG\r\n\x1a\n"), ContainerMagic::Png);
        assert_eq!(classify_container_magic(b"RIFF\x00\x00\x00\x00WAVE"), ContainerMagic::RiffWave);
        assert_eq!(classify_container_magic(b"unknown"), ContainerMagic::Unknown);
    }

    #[test]
    fn inspects_synthetic_emi_bytes() {
        let emi = synthetic_emi(b"hello-bof3");
        assert_eq!(classify_container_magic(&emi), ContainerMagic::Emi);
        let summary = inspect_emi_bytes(&emi).expect("parse synthetic EMI");
        assert_eq!(summary.entry_count, 1);
        assert_eq!(summary.total_payload_bytes, 10);
        assert_eq!(summary.entries[0].ram_ptr, 0x8001_0000);
    }

    #[test]
    fn rejects_invalid_emi_and_vab_bytes() {
        assert!(inspect_emi_bytes(b"not-an-emi").is_err());
        assert!(inspect_vab_header(b"bad").is_err());
    }
}
