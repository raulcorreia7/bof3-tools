// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Generic asset codec runner and derived-output list handle (`bof3-assets`).

use std::ffi::{CString, c_char};
use std::ptr;

use bof3_assets::codec::{self, Direction, Index, Job};
use bof3_assets::decode;
use serde::Serialize;

use crate::bytes::{Bof3Bytes, clear_out_bytes, write_out_bytes};
use crate::error::{
    BOF3_ERR_ENCODE, BOF3_ERR_INVALID_ARGUMENT, BOF3_ERR_NOT_FOUND, BOF3_ERR_OUT_OF_RANGE, BOF3_ERR_PARSE, BOF3_ERR_UNSUPPORTED, Bof3Status, borrow_handle, clear_out_ptr, ffi_guard, ffi_void_guard,
    read_cstr, read_opt_cstr, read_opt_slice, read_slice, sanitize_cstring, write_out,
};
use crate::formats::{Bof3Format, format_from_id};

/// Fixed-width codec direction matching `enum bof3_codec_direction_id`.
pub type Bof3CodecDirection = i32;

pub const BOF3_CODEC_EXPORT: Bof3CodecDirection = 0;
pub const BOF3_CODEC_IMPORT: Bof3CodecDirection = 1;

fn decode_direction(value: Bof3CodecDirection) -> Option<Direction> {
    match value {
        BOF3_CODEC_EXPORT => Some(Direction::Export),
        BOF3_CODEC_IMPORT => Some(Direction::Import),
        _ => None,
    }
}

/// Inputs for one `bof3-assets` codec conversion.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3CodecJob {
    pub name: *const c_char,
    pub input: *const u8,
    pub input_len: usize,
    pub companion: *const u8,
    pub companion_len: usize,
    pub has_index: u8,
    pub index: u32,
    pub has_load_arg: u8,
    pub load_arg: u32,
}

/// Runs any registered codec in `bof3_assets::codec::CODECS` by `asset_type` name.
///
/// # Safety
/// `asset_type` must be a valid C string; `job` must point to a valid [`Bof3CodecJob`] whose buffer pointers are readable; `out_bytes` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_asset_codec_run(asset_type: *const c_char, direction: Bof3CodecDirection, job: *const Bof3CodecJob, out_bytes: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { clear_out_bytes(out_bytes) };
        // SAFETY: Caller guarantees `asset_type` is a valid C string if non-null.
        let asset_type = unsafe { read_cstr(asset_type, "asset_type") }?;
        let direction = decode_direction(direction).ok_or_else(|| (BOF3_ERR_INVALID_ARGUMENT, format!("unknown codec direction {direction}")))?;
        // SAFETY: Caller guarantees `job` points to a readable `Bof3CodecJob` if non-null.
        let job = unsafe { borrow_handle(job, "job") }?;

        let codec = codec::find(asset_type).ok_or_else(|| (BOF3_ERR_NOT_FOUND, format!("unknown asset codec {asset_type:?}")))?;
        let op = codec.op(direction).ok_or_else(|| {
            let verb = match direction {
                Direction::Export => "export",
                Direction::Import => "import",
            };
            (BOF3_ERR_UNSUPPORTED, format!("codec {asset_type:?} does not support {verb}"))
        })?;

        // SAFETY: Caller guarantees `job.name` is a valid C string when non-null.
        let name = unsafe { read_opt_cstr(job.name, "job.name") }?;
        // SAFETY: Caller guarantees `job.input` is readable for `job.input_len` bytes.
        let input = unsafe { read_slice(job.input, job.input_len, "job.input") }?;
        // SAFETY: Caller guarantees `job.companion` is readable for `job.companion_len` bytes when non-null.
        let companion = unsafe { read_opt_slice(job.companion, job.companion_len, "job.companion") }?;

        if op.named && name.is_none_or(str::is_empty) {
            return Err((BOF3_ERR_INVALID_ARGUMENT, op.needs_input.to_string()));
        }
        if op.files >= 2 && companion.is_none() {
            return Err((BOF3_ERR_INVALID_ARGUMENT, op.needs_input.to_string()));
        }
        if let Some(flag) = op.companion_flag
            && companion.is_none()
        {
            return Err((BOF3_ERR_INVALID_ARGUMENT, flag.missing.to_string()));
        }
        if let Index::Required(missing) = op.index
            && job.has_index == 0
        {
            return Err((BOF3_ERR_INVALID_ARGUMENT, missing.to_string()));
        }

        let rust_job = Job { name, input, companion, index: (job.has_index != 0).then_some(job.index), load_arg: (job.has_load_arg != 0).then_some(job.load_arg) };
        let err_status = match direction {
            Direction::Export => BOF3_ERR_PARSE,
            Direction::Import => BOF3_ERR_ENCODE,
        };
        let output = (op.run)(&rust_job).map_err(|error| (err_status, format!("codec {asset_type}: {error}")))?;
        // SAFETY: Caller guarantees `out_bytes` is writable if non-null.
        unsafe { write_out_bytes(out_bytes, output, "out_bytes") }
    })
}

#[derive(Serialize)]
struct CodecOpJson {
    files: usize,
    named: bool,
    companion_flag: Option<&'static str>,
    index: &'static str,
    load_arg: bool,
    extension: &'static str,
}

#[derive(Serialize)]
struct CodecJson {
    asset_type: &'static str,
    export: Option<CodecOpJson>,
    import: Option<CodecOpJson>,
}

fn describe_op(op: &codec::Op) -> CodecOpJson {
    let index = match op.index {
        Index::No => "none",
        Index::Optional => "optional",
        Index::Required(_) => "required",
    };
    CodecOpJson { files: op.files, named: op.named, companion_flag: op.companion_flag.map(|flag| flag.flag), index, load_arg: op.load_arg, extension: op.extension }
}

/// Returns a UTF-8 JSON array describing every codec registered in `bof3_assets::codec::CODECS`.
///
/// # Safety
/// `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_asset_codec_list_json(out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        let list: Vec<CodecJson> =
            codec::CODECS.iter().map(|entry| CodecJson { asset_type: entry.asset_type, export: entry.export.as_ref().map(describe_op), import: entry.import.as_ref().map(describe_op) }).collect();
        let json = serde_json::to_vec_pretty(&list).map_err(|error| (BOF3_ERR_ENCODE, format!("serialize codec list: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

struct DerivedEntry {
    role: CString,
    extension: CString,
    data: Vec<u8>,
}

/// Opaque list of derived files produced by [`bof3_asset_derive`].
pub struct Bof3DerivedList {
    items: Vec<DerivedEntry>,
}

/// Borrowed view of one derived file inside a [`Bof3DerivedList`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3DerivedItem {
    pub role: *const c_char,
    pub extension: *const c_char,
    pub data: *const u8,
    pub len: usize,
}

/// Runs `bof3_assets::decode::derive` for `format` and returns an opaque list of derived files.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes when `payload_len > 0`; `out_list` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_asset_derive(format: Bof3Format, load_arg: u32, payload: *const u8, payload_len: usize, out_list: *mut *mut Bof3DerivedList) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_list` is writable if non-null.
        unsafe { clear_out_ptr(out_list) };
        let format = format_from_id(format).ok_or_else(|| (BOF3_ERR_INVALID_ARGUMENT, format!("unknown format id {format}")))?;
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let derived = decode::derive(format, load_arg, bytes).map_err(|error| (BOF3_ERR_PARSE, format!("derive {}: {error}", format.name())))?;
        let items = derived.into_iter().map(|item| DerivedEntry { role: sanitize_cstring(item.role), extension: sanitize_cstring(item.extension), data: item.data }).collect();
        let handle = Box::into_raw(Box::new(Bof3DerivedList { items }));
        // SAFETY: Caller guarantees `out_list` is writable if non-null.
        if let Err(err) = unsafe { write_out(out_list, handle, "out_list") } {
            // SAFETY: `handle` was just allocated by `Box::into_raw`.
            unsafe { drop(Box::from_raw(handle)) };
            return Err(err);
        }
        Ok(())
    })
}

/// Releases a derived list handle. Safe on `NULL`.
///
/// # Safety
/// `list` must be `NULL` or a live handle returned by [`bof3_asset_derive`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_derived_list_free(list: *mut Bof3DerivedList) {
    ffi_void_guard(|| {
        if !list.is_null() {
            // SAFETY: Caller transfers ownership of a live `Bof3DerivedList` handle.
            unsafe { drop(Box::from_raw(list)) };
        }
    });
}

/// Writes the number of derived items in `list`.
///
/// # Safety
/// `list` must be a live handle and `out_count` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_derived_list_count(list: *const Bof3DerivedList, out_count: *mut usize) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `list` is a live handle if non-null.
        let list = unsafe { borrow_handle(list, "list") }?;
        // SAFETY: Caller guarantees `out_count` is writable if non-null.
        unsafe { write_out(out_count, list.items.len(), "out_count") }
    })
}

/// Writes a borrowed view of derived item `index` valid while `list` stays open.
///
/// # Safety
/// `list` must be a live handle and `out_item` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_derived_list_get(list: *const Bof3DerivedList, index: usize, out_item: *mut Bof3DerivedItem) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `list` is a live handle if non-null.
        let list = unsafe { borrow_handle(list, "list") }?;
        let entry = list.items.get(index).ok_or_else(|| (BOF3_ERR_OUT_OF_RANGE, format!("derived item index {index} out of range (count {})", list.items.len())))?;
        let item =
            Bof3DerivedItem { role: entry.role.as_ptr(), extension: entry.extension.as_ptr(), data: if entry.data.is_empty() { ptr::null() } else { entry.data.as_ptr() }, len: entry.data.len() };
        // SAFETY: Caller guarantees `out_item` is writable if non-null.
        unsafe { write_out(out_item, item, "out_item") }
    })
}
