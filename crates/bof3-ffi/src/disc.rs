// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Opaque disc image handle backed by `psx-cd`.

use std::ffi::{CString, c_char};
use std::path::Path;

use psx_cd::{Entry, Image};

use crate::bytes::{Bof3Bytes, clear_out_bytes, write_out_bytes};
use crate::error::{
    BOF3_ERR_INVALID_ARGUMENT, BOF3_ERR_IO, BOF3_ERR_NOT_FOUND, BOF3_ERR_OUT_OF_RANGE, Bof3Status, borrow_handle, borrow_handle_mut, clear_out_ptr, ffi_guard, ffi_void_guard, read_cstr,
    sanitize_cstring, write_out,
};

/// One cached ISO 9660 directory/file entry with a stable C string path.
pub(crate) struct DiscEntry {
    pub(crate) entry: Entry,
    pub(crate) path_str: String,
    pub(crate) path_cstr: CString,
}

/// Opaque disc image handle.
pub struct Bof3Disc {
    image: Image,
    entries: Vec<DiscEntry>,
}

impl Bof3Disc {
    pub(crate) fn entries(&self) -> &[DiscEntry] {
        &self.entries
    }

    pub(crate) fn read_entry(&mut self, index: usize) -> Result<Vec<u8>, psx_cd::Error> {
        let entry = self.entries[index].entry.clone();
        self.image.read_file(&entry)
    }
}

/// Metadata for one ISO 9660 entry inside a disc image.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3DiscFileInfo {
    pub path: *const c_char,
    pub lba: u32,
    pub size: u32,
    pub is_directory: u8,
    pub is_xa: u8,
}

/// Opens a PlayStation disc image (`.cue`, `.bin`, `.iso`) and reads its ISO 9660 table.
///
/// # Safety
/// `path` must be a valid NUL-terminated UTF-8 string and `out_disc` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_disc_open(path: *const c_char, out_disc: *mut *mut Bof3Disc) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_disc` is writable if non-null.
        unsafe { clear_out_ptr(out_disc) };
        // SAFETY: Caller guarantees `path` is a valid C string if non-null.
        let path = unsafe { read_cstr(path, "path") }?;
        let mut image = Image::open(Path::new(path)).map_err(|error| (BOF3_ERR_IO, format!("open disc {path}: {error}")))?;
        let raw_entries = image.entries().map_err(|error| (BOF3_ERR_IO, format!("read ISO 9660 table of {path}: {error}")))?;
        let entries = raw_entries
            .into_iter()
            .map(|entry| {
                let path_str = entry.path.to_string_lossy().replace('\\', "/");
                let path_cstr = sanitize_cstring(path_str.clone());
                DiscEntry { entry, path_str, path_cstr }
            })
            .collect();
        let handle = Box::into_raw(Box::new(Bof3Disc { image, entries }));
        // SAFETY: Caller guarantees `out_disc` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_disc, handle, "out_disc") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Closes a disc handle. Safe on `NULL`.
///
/// # Safety
/// `disc` must be `NULL` or a live handle returned by [`bof3_disc_open`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_disc_close(disc: *mut Bof3Disc) {
    ffi_void_guard(|| {
        if !disc.is_null() {
            // SAFETY: Caller transfers ownership of a live `Bof3Disc` handle.
            unsafe { drop(Box::from_raw(disc)) };
        }
    });
}

/// Writes the number of ISO 9660 entries in `disc`.
///
/// # Safety
/// `disc` must be a live handle and `out_count` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_disc_file_count(disc: *const Bof3Disc, out_count: *mut usize) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `disc` is a live handle if non-null.
        let disc = unsafe { borrow_handle(disc, "disc") }?;
        // SAFETY: Caller guarantees `out_count` is writable if non-null.
        unsafe { write_out(out_count, disc.entries.len(), "out_count") }
    })
}

/// Writes metadata for ISO 9660 entry `index`.
///
/// # Safety
/// `disc` must be a live handle and `out_info` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_disc_file_info(disc: *const Bof3Disc, index: usize, out_info: *mut Bof3DiscFileInfo) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `disc` is a live handle if non-null.
        let disc = unsafe { borrow_handle(disc, "disc") }?;
        let item = disc.entries.get(index).ok_or_else(|| (BOF3_ERR_OUT_OF_RANGE, format!("disc entry index {index} out of range (count {})", disc.entries.len())))?;
        let info = Bof3DiscFileInfo { path: item.path_cstr.as_ptr(), lba: item.entry.lba, size: item.entry.size, is_directory: u8::from(item.entry.is_directory), is_xa: u8::from(item.entry.is_xa) };
        // SAFETY: Caller guarantees `out_info` is writable if non-null.
        unsafe { write_out(out_info, info, "out_info") }
    })
}

/// Reads a file from `disc` by disc-relative path.
///
/// # Safety
/// `disc` must be a live exclusive handle, `disc_path` a valid C string and `out_bytes` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_disc_read_file(disc: *mut Bof3Disc, disc_path: *const c_char, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `disc` is a live exclusive handle if non-null.
        let disc = unsafe { borrow_handle_mut(disc, "disc") }?;
        // SAFETY: Caller guarantees `disc_path` is a valid C string if non-null.
        let requested = unsafe { read_cstr(disc_path, "disc_path") }?;
        let normalized = requested.replace('\\', "/");
        let needle = normalized.trim_start_matches('/');
        let index = disc
            .entries
            .iter()
            .position(|item| item.path_str == needle)
            .or_else(|| disc.entries.iter().position(|item| item.path_str.eq_ignore_ascii_case(needle)))
            .ok_or_else(|| (BOF3_ERR_NOT_FOUND, format!("disc file not found: {requested}")))?;
        if disc.entries[index].entry.is_directory {
            return Err((BOF3_ERR_INVALID_ARGUMENT, format!("disc path is a directory: {requested}")));
        }
        let bytes = disc.read_entry(index).map_err(|error| (BOF3_ERR_IO, format!("read disc file {requested}: {error}")))?;
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, bytes, "out_bytes") }
    })
}

/// Reads a non-directory file from `disc` by ISO 9660 entry index.
///
/// # Safety
/// `disc` must be a live exclusive handle and `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_disc_read_file_at(disc: *mut Bof3Disc, index: usize, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `disc` is a live exclusive handle if non-null.
        let disc = unsafe { borrow_handle_mut(disc, "disc") }?;
        let item = disc.entries.get(index).ok_or_else(|| (BOF3_ERR_OUT_OF_RANGE, format!("disc entry index {index} out of range (count {})", disc.entries.len())))?;
        if item.entry.is_directory {
            return Err((BOF3_ERR_INVALID_ARGUMENT, format!("disc entry {index} ({}) is a directory", item.path_str)));
        }
        let bytes = disc.read_entry(index).map_err(|error| (BOF3_ERR_IO, format!("read disc entry {index}: {error}")))?;
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, bytes, "out_bytes") }
    })
}
