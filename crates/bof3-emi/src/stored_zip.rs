// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Deterministic `no_std + alloc` stored PKZIP encoder and IEEE CRC-32.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// Errors emitted while validating paths or encoding a deterministic stored ZIP archive.
#[derive(Debug, Clone, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("unsafe archive path: {0:?}")]
    UnsafePath(String),
    #[error("unsafe archive path segment in {0:?}")]
    UnsafeSegment(String),
    #[error("entry path too long: {0}")]
    PathTooLong(String),
    #[error("entry exceeds 4 GiB limit: {0}")]
    EntryTooLarge(String),
    #[error("archive exceeds 4 GiB ZIP32 offset limit")]
    ArchiveTooLarge,
    #[error("too many archive entries")]
    TooManyEntries,
    #[error("central directory exceeds 4 GiB")]
    CentralDirTooLarge,
}

const LOCAL_FILE_SIG: u32 = 0x0403_4B50;
const CENTRAL_DIR_SIG: u32 = 0x0201_4B50;
const END_OF_CD_SIG: u32 = 0x0605_4B50;
const VERSION_NEEDED: u16 = 20;
const METHOD_STORED: u16 = 0;
const FLAG_UTF8: u16 = 1 << 11;

/// Fixed DOS modification time (`00:00:00`) for byte-reproducible archives.
pub const FIXED_DOS_TIME: u16 = 0x0000;
/// Fixed DOS modification date (`1980-01-01`) for byte-reproducible archives.
pub const FIXED_DOS_DATE: u16 = 0x0021;

/// Computes IEEE 802.3 CRC-32 using SIMD dispatch on `std` targets and slicing-by-8 in `no_std`.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

/// Validates a relative archive entry path against traversal, absolute paths, and drive prefixes.
pub fn validate_path(path: &str) -> Result<(), Error> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(Error::UnsafePath(String::from(path)));
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." || segment.contains(':') {
            return Err(Error::UnsafeSegment(String::from(path)));
        }
    }
    Ok(())
}

/// Encodes sorted `(path, bytes)` entries into deterministic stored PKZIP bytes in memory.
pub fn encode(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, Error> {
    let mut central_cap = 0usize;
    let mut local_cap = 0usize;
    for (name, data) in entries {
        central_cap = central_cap.saturating_add(46 + name.len());
        local_cap = local_cap.saturating_add(30 + name.len() + data.len());
    }
    let out_cap = local_cap.saturating_add(central_cap).saturating_add(22);
    encode_with_capacity(entries.iter().map(|(name, data)| (name.as_str(), data.as_slice())), false, out_cap, central_cap)
}

/// Encodes an ordered iterator of `(path, bytes)` entries into deterministic stored PKZIP bytes.
/// When `allow_utf8_flag` is true, non-ASCII entry names set ZIP general-purpose bit 11.
pub fn encode_slice<'a>(entries: impl IntoIterator<Item = (&'a str, &'a [u8])>, allow_utf8_flag: bool) -> Result<Vec<u8>, Error> {
    encode_with_capacity(entries, allow_utf8_flag, 0, 0)
}

fn encode_with_capacity<'a>(entries: impl IntoIterator<Item = (&'a str, &'a [u8])>, allow_utf8_flag: bool, out_cap: usize, central_cap: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(out_cap);
    let mut central = Vec::with_capacity(central_cap);
    let mut count = 0u16;

    for (name, data) in entries {
        validate_path(name)?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| Error::PathTooLong(String::from(name)))?;
        let data_len = u32::try_from(data.len()).map_err(|_| Error::EntryTooLarge(String::from(name)))?;
        let offset = u32::try_from(out.len()).map_err(|_| Error::ArchiveTooLarge)?;
        let sum = crc32(data);
        let flags = if allow_utf8_flag && !name.is_ascii() { FLAG_UTF8 } else { 0 };

        out.extend_from_slice(&LOCAL_FILE_SIG.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&METHOD_STORED.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        out.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
        out.extend_from_slice(&sum.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&CENTRAL_DIR_SIG.to_le_bytes());
        central.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        central.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&METHOD_STORED.to_le_bytes());
        central.extend_from_slice(&FIXED_DOS_TIME.to_le_bytes());
        central.extend_from_slice(&FIXED_DOS_DATE.to_le_bytes());
        central.extend_from_slice(&sum.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        count = count.checked_add(1).ok_or(Error::TooManyEntries)?;
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| Error::ArchiveTooLarge)?;
    let cd_size = u32::try_from(central.len()).map_err(|_| Error::CentralDirTooLarge)?;
    out.extend_from_slice(&central);

    out.extend_from_slice(&END_OF_CD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}
