// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Opaque EMI archive handle, packer, LZ77/LZSS codecs and text codec (`bof3-emi`).

use std::ffi::c_char;
use std::fs;
use std::ptr;
use std::slice;

use bof3_emi::pack::{self, Payload};
use bof3_emi::text::codec::{self as text_codec, Encoding};
use bof3_emi::{Archive, lz77, lzss};
use bof3_formats::{Format, classify, registry};

use crate::bytes::{Bof3Bytes, clear_out_bytes, write_out_bytes};
use crate::error::{
    BOF3_ERR_ENCODE, BOF3_ERR_INVALID_ARGUMENT, BOF3_ERR_INVALID_UTF8, BOF3_ERR_IO, BOF3_ERR_NULL_POINTER, BOF3_ERR_OUT_OF_RANGE, BOF3_ERR_PARSE, Bof3Status, borrow_handle, clear_out_ptr, ffi_guard,
    ffi_void_guard, read_cstr, read_slice, write_out,
};
use crate::formats::{Bof3Format, format_to_id};

/// Fixed-width text encoding selector matching `bof3_text_encoding_id`.
pub type Bof3TextEncoding = i32;

pub const BOF3_TEXT_MESSAGE: Bof3TextEncoding = 0;
pub const BOF3_TEXT_NAME: Bof3TextEncoding = 1;
pub const BOF3_TEXT_ASCII: Bof3TextEncoding = 2;

fn decode_text_encoding(value: Bof3TextEncoding) -> Option<Encoding> {
    match value {
        BOF3_TEXT_MESSAGE => Some(Encoding::Message),
        BOF3_TEXT_NAME => Some(Encoding::Name),
        BOF3_TEXT_ASCII => Some(Encoding::Ascii),
        _ => None,
    }
}

/// Opaque EMI archive handle holding the raw container bytes, parsed table and entry formats.
pub struct Bof3Emi {
    bytes: Vec<u8>,
    archive: Archive,
    formats: Vec<Format>,
}

impl Bof3Emi {
    fn from_bytes(bytes: Vec<u8>) -> Result<Self, bof3_emi::Error> {
        let archive = Archive::parse(&bytes)?;
        let formats = (0..archive.entries().len()).map(|index| classify(&archive.entries()[index], archive.payload(&bytes, index).unwrap_or(&[]))).collect();
        Ok(Self { bytes, archive, formats })
    }
}

/// Table metadata and classified format of one EMI entry.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3EmiEntryInfo {
    pub size: u32,
    pub ram_ptr: u32,
    pub first_word: u32,
    pub file_type: u16,
    pub offset: u64,
    pub format: Bof3Format,
}

/// Input entry for [`bof3_emi_pack`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3EmiPackEntry {
    pub data: *const u8,
    pub len: usize,
    pub file_type: u16,
    pub ram_ptr: u32,
}

/// Parses an EMI container from a byte slice (copied into the handle) and classifies its entries.
///
/// # Safety
/// `data` must be valid for reads of `len` bytes when `len > 0`; `out_emi` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_open_bytes(data: *const u8, len: usize, out_emi: *mut *mut Bof3Emi) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_emi` is writable if non-null.
        unsafe { clear_out_ptr(out_emi) };
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let slice = unsafe { read_slice(data, len, "data") }?;
        let emi = Bof3Emi::from_bytes(slice.to_vec()).map_err(|error| (BOF3_ERR_PARSE, format!("parse EMI archive: {error}")))?;
        let handle = Box::into_raw(Box::new(emi));
        // SAFETY: Caller guarantees `out_emi` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_emi, handle, "out_emi") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Opens an EMI container from a file path on disk and classifies its entries.
///
/// # Safety
/// `path` must be a valid NUL-terminated UTF-8 string and `out_emi` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_open_file(path: *const c_char, out_emi: *mut *mut Bof3Emi) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_emi` is writable if non-null.
        unsafe { clear_out_ptr(out_emi) };
        // SAFETY: Caller guarantees `path` is a valid C string if non-null.
        let path = unsafe { read_cstr(path, "path") }?;
        let bytes = fs::read(path).map_err(|error| (BOF3_ERR_IO, format!("read EMI file {path}: {error}")))?;
        let emi = Bof3Emi::from_bytes(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("parse EMI file {path}: {error}")))?;
        let handle = Box::into_raw(Box::new(emi));
        // SAFETY: Caller guarantees `out_emi` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_emi, handle, "out_emi") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Closes an EMI handle. Safe on `NULL`.
///
/// # Safety
/// `emi` must be `NULL` or a live handle returned by [`bof3_emi_open_bytes`] or [`bof3_emi_open_file`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_close(emi: *mut Bof3Emi) {
    ffi_void_guard(|| {
        if !emi.is_null() {
            // SAFETY: Caller transfers ownership of a live `Bof3Emi` handle.
            unsafe { drop(Box::from_raw(emi)) };
        }
    });
}

/// Writes the container header version field.
///
/// # Safety
/// `emi` must be a live handle and `out_version` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_version(emi: *const Bof3Emi, out_version: *mut u32) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `emi` is a live handle if non-null.
        let emi = unsafe { borrow_handle(emi, "emi") }?;
        // SAFETY: Caller guarantees `out_version` is writable if non-null.
        unsafe { write_out(out_version, emi.archive.version(), "out_version") }
    })
}

/// Writes the number of entries in `emi`.
///
/// # Safety
/// `emi` must be a live handle and `out_count` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_entry_count(emi: *const Bof3Emi, out_count: *mut usize) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `emi` is a live handle if non-null.
        let emi = unsafe { borrow_handle(emi, "emi") }?;
        // SAFETY: Caller guarantees `out_count` is writable if non-null.
        unsafe { write_out(out_count, emi.archive.entries().len(), "out_count") }
    })
}

/// Writes table metadata and classified format for entry `index`.
///
/// # Safety
/// `emi` must be a live handle and `out_info` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_entry_info(emi: *const Bof3Emi, index: usize, out_info: *mut Bof3EmiEntryInfo) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `emi` is a live handle if non-null.
        let emi = unsafe { borrow_handle(emi, "emi") }?;
        let entries = emi.archive.entries();
        let entry = entries.get(index).ok_or_else(|| (BOF3_ERR_OUT_OF_RANGE, format!("EMI entry index {index} out of range (count {})", entries.len())))?;
        let info = Bof3EmiEntryInfo { size: entry.size, ram_ptr: entry.ram_ptr, first_word: entry.first4, file_type: entry.file_type, offset: entry.offset, format: format_to_id(emi.formats[index]) };
        // SAFETY: Caller guarantees `out_info` is writable if non-null.
        unsafe { write_out(out_info, info, "out_info") }
    })
}

/// Copies entry `index`'s payload into an owned buffer.
///
/// # Safety
/// `emi` must be a live handle and `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_entry_payload(emi: *const Bof3Emi, index: usize, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `emi` is a live handle if non-null.
        let emi = unsafe { borrow_handle(emi, "emi") }?;
        let count = emi.archive.entries().len();
        if index >= count {
            return Err((BOF3_ERR_OUT_OF_RANGE, format!("EMI entry index {index} out of range (count {count})")));
        }
        let payload = emi.archive.payload(&emi.bytes, index).map_err(|error| (BOF3_ERR_PARSE, format!("read EMI payload {index}: {error}")))?;
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, payload.to_vec(), "out_bytes") }
    })
}

/// Returns a borrowed read-only view of entry `index`'s payload valid while `emi` stays open.
///
/// # Safety
/// `emi` must be a live handle; `out_data` and `out_len` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_entry_payload_view(emi: *const Bof3Emi, index: usize, out_data: *mut *const u8, out_len: *mut usize) -> Bof3Status {
    ffi_guard(|| {
        if !out_data.is_null() {
            // SAFETY: Caller guarantees `out_data` is writable if non-null.
            unsafe { out_data.write(ptr::null()) };
        }
        if !out_len.is_null() {
            // SAFETY: Caller guarantees `out_len` is writable if non-null.
            unsafe { out_len.write(0) };
        }
        // SAFETY: Caller guarantees `emi` is a live handle if non-null.
        let emi = unsafe { borrow_handle(emi, "emi") }?;
        let count = emi.archive.entries().len();
        if index >= count {
            return Err((BOF3_ERR_OUT_OF_RANGE, format!("EMI entry index {index} out of range (count {count})")));
        }
        let payload = emi.archive.payload(&emi.bytes, index).map_err(|error| (BOF3_ERR_PARSE, format!("read EMI payload {index}: {error}")))?;
        let data_ptr = if payload.is_empty() { ptr::null() } else { payload.as_ptr() };
        // SAFETY: Caller guarantees `out_data` and `out_len` are writable if non-null.
        unsafe { write_out(out_data, data_ptr, "out_data") }?;
        // SAFETY: Caller guarantees `out_len` is writable if non-null.
        unsafe { write_out(out_len, payload.len(), "out_len") }
    })
}

/// Serializes the container's `emi.json` manifest with format labels as UTF-8 JSON.
///
/// # Safety
/// `emi` must be a live handle and `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_manifest_json(emi: *const Bof3Emi, typed_names: u8, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `emi` is a live handle if non-null.
        let emi = unsafe { borrow_handle(emi, "emi") }?;
        let json = registry::manifest_json(&emi.archive, &emi.bytes, typed_names != 0);
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json.into_bytes(), "out_json") }
    })
}

/// Packs payloads into a byte-exact retail EMI container.
///
/// # Safety
/// `entries` must point to `entry_count` readable [`Bof3EmiPackEntry`] records and `out_archive` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_emi_pack(archive_version: u32, entries: *const Bof3EmiPackEntry, entry_count: usize, out_archive: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_archive` is writable if non-null.
        unsafe { clear_out_bytes(out_archive) };
        if entry_count == 0 {
            return Err((BOF3_ERR_INVALID_ARGUMENT, "pack requires at least one entry".to_string()));
        }
        if entries.is_null() {
            return Err((BOF3_ERR_NULL_POINTER, "entries must not be NULL".to_string()));
        }
        if !entries.is_aligned() {
            return Err((BOF3_ERR_INVALID_ARGUMENT, "entries pointer is misaligned".to_string()));
        }
        // SAFETY: `entries` is non-null, aligned, and caller guarantees `entry_count` readable items.
        let raw_entries = unsafe { slice::from_raw_parts(entries, entry_count) };
        let mut payloads = Vec::with_capacity(entry_count);
        for (index, item) in raw_entries.iter().enumerate() {
            // SAFETY: Caller guarantees each entry's `(data, len)` is readable.
            let bytes = unsafe { read_slice(item.data, item.len, &format!("entries[{index}].data")) }?;
            payloads.push(Payload { bytes, file_type: item.file_type, ram_ptr: item.ram_ptr });
        }
        let archive = pack::payloads(archive_version, &payloads).map_err(|error| (BOF3_ERR_ENCODE, format!("pack EMI archive: {error}")))?;
        // SAFETY: Caller guarantees `out_archive` is writable if non-null.
        unsafe { write_out_bytes(out_archive, archive, "out_archive") }
    })
}

/// Decodes a type-1 LZ77 payload.
///
/// # Safety
/// `data` must be valid for reads of `len` bytes when `len > 0`; `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_lz77_decode(data: *const u8, len: usize, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let input = unsafe { read_slice(data, len, "data") }?;
        let decoded = lz77::decode(input).map_err(|error| (BOF3_ERR_PARSE, format!("LZ77 decode: {error}")))?;
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, decoded, "out_bytes") }
    })
}

/// Encodes bytes as a type-1 LZ77 payload.
///
/// # Safety
/// `data` must be valid for reads of `len` bytes when `len > 0`; `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_lz77_encode(data: *const u8, len: usize, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let input = unsafe { read_slice(data, len, "data") }?;
        let encoded = lz77::encode(input);
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, encoded, "out_bytes") }
    })
}

/// Decodes a transfer-queue LZSS stream to `expected_len` bytes. `out_consumed` may be `NULL`.
///
/// # Safety
/// `data` must be valid for reads of `len` bytes when `len > 0`; `out_bytes` and optional `out_consumed` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_lzss_decode(data: *const u8, len: usize, expected_len: usize, out_bytes: *mut Bof3Bytes, out_consumed: *mut usize) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        if !out_consumed.is_null() {
            // SAFETY: Caller guarantees `out_consumed` is writable if non-null.
            unsafe { out_consumed.write(0) };
        }
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let input = unsafe { read_slice(data, len, "data") }?;
        let (decoded, consumed) = lzss::decode(input, expected_len).map_err(|error| (BOF3_ERR_PARSE, format!("LZSS decode: {error}")))?;
        if !out_consumed.is_null() {
            // SAFETY: Caller guarantees `out_consumed` is writable when non-null.
            unsafe { out_consumed.write(consumed) };
        }
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, decoded, "out_bytes") }
    })
}

/// Encodes bytes with the transfer-queue LZSS codec.
///
/// # Safety
/// `data` must be valid for reads of `len` bytes when `len > 0`; `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_lzss_encode(data: *const u8, len: usize, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let input = unsafe { read_slice(data, len, "data") }?;
        let encoded = lzss::encode(input);
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, encoded, "out_bytes") }
    })
}

/// Decodes game text bytes into UTF-8 text with `{TAG}` markers.
///
/// # Safety
/// `data` must be valid for reads of `len` bytes when `len > 0`; `out_utf8` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_text_decode(encoding: Bof3TextEncoding, data: *const u8, len: usize, out_utf8: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_utf8` is writable if non-null.
        unsafe { clear_out_bytes(out_utf8) };
        let encoding = decode_text_encoding(encoding).ok_or_else(|| (BOF3_ERR_INVALID_ARGUMENT, format!("unknown text encoding {encoding}")))?;
        // SAFETY: Caller guarantees `data` is readable for `len` bytes.
        let input = unsafe { read_slice(data, len, "data") }?;
        let decoded = text_codec::decode(encoding, input);
        // SAFETY: Caller guarantees `out_utf8` is writable if non-null.
        unsafe { write_out_bytes(out_utf8, decoded.into_bytes(), "out_utf8") }
    })
}

/// Encodes UTF-8 text with `{TAG}` markers back into game text bytes.
///
/// # Safety
/// `utf8` must be valid for reads of `utf8_len` bytes when `utf8_len > 0`; `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_text_encode(encoding: Bof3TextEncoding, utf8: *const u8, utf8_len: usize, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        let encoding = decode_text_encoding(encoding).ok_or_else(|| (BOF3_ERR_INVALID_ARGUMENT, format!("unknown text encoding {encoding}")))?;
        // SAFETY: Caller guarantees `utf8` is readable for `utf8_len` bytes.
        let input = unsafe { read_slice(utf8, utf8_len, "utf8") }?;
        let text = std::str::from_utf8(input).map_err(|error| (BOF3_ERR_INVALID_UTF8, format!("utf8 is not valid UTF-8: {error}")))?;
        let encoded = text_codec::encode(encoding, text).map_err(|error| (BOF3_ERR_ENCODE, format!("text encode: {error}")))?;
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, encoded, "out_bytes") }
    })
}
