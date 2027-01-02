// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Error codes, thread-local error messages, panic boundaries and pointer checks.

use std::any::Any;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

/// Fixed-width status code returned by every fallible C ABI function.
pub type Bof3Status = i32;

pub const BOF3_OK: Bof3Status = 0;
pub const BOF3_ERR_NULL_POINTER: Bof3Status = 1;
pub const BOF3_ERR_INVALID_ARGUMENT: Bof3Status = 2;
pub const BOF3_ERR_INVALID_UTF8: Bof3Status = 3;
pub const BOF3_ERR_OUT_OF_RANGE: Bof3Status = 4;
pub const BOF3_ERR_NOT_FOUND: Bof3Status = 5;
pub const BOF3_ERR_IO: Bof3Status = 6;
pub const BOF3_ERR_PARSE: Bof3Status = 7;
pub const BOF3_ERR_ENCODE: Bof3Status = 8;
pub const BOF3_ERR_UNSUPPORTED: Bof3Status = 9;
pub const BOF3_ERR_INTERNAL_PANIC: Bof3Status = 10;

/// Internal fallible result carrying a C status code and diagnostic text.
pub(crate) type FfiResult<T> = Result<T, (Bof3Status, String)>;

thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Replaces interior NUL bytes so error text always converts into a C string.
pub(crate) fn sanitize_cstring(text: impl Into<String>) -> CString {
    let mut text = text.into();
    if text.as_bytes().contains(&0) {
        text = text.replace('\0', " ");
    }
    CString::new(text).expect("interior NUL bytes were stripped")
}

pub(crate) fn set_last_error(message: impl Into<String>) {
    let cstr = sanitize_cstring(message);
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = Some(cstr);
    });
}

pub(crate) fn clear_last_error() {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = None;
    });
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        format!("internal panic: {text}")
    } else if let Some(text) = payload.downcast_ref::<String>() {
        format!("internal panic: {text}")
    } else {
        "internal panic: non-string payload".to_string()
    }
}

/// Runs a fallible FFI operation inside `catch_unwind` and records any error on the thread.
pub(crate) fn ffi_guard<F>(body: F) -> Bof3Status
where
    F: FnOnce() -> FfiResult<()>,
{
    clear_last_error();
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(())) => BOF3_OK,
        Ok(Err((status, message))) => {
            set_last_error(message);
            status
        }
        Err(payload) => {
            set_last_error(panic_message(payload));
            BOF3_ERR_INTERNAL_PANIC
        }
    }
}

/// Runs a void FFI operation inside `catch_unwind` so a panic never unwinds across C.
pub(crate) fn ffi_void_guard<F>(body: F)
where
    F: FnOnce(),
{
    if let Err(payload) = catch_unwind(AssertUnwindSafe(body)) {
        set_last_error(panic_message(payload));
    }
}

/// Reads a required NUL-terminated UTF-8 C string.
///
/// # Safety
/// When non-null, `ptr` must point to a valid NUL-terminated byte string for the call's duration.
pub(crate) unsafe fn read_cstr<'a>(ptr: *const c_char, name: &str) -> FfiResult<&'a str> {
    if ptr.is_null() {
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL")));
    }
    // SAFETY: Caller guarantees `ptr` points to a valid NUL-terminated C string.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().map_err(|error| (BOF3_ERR_INVALID_UTF8, format!("{name} is not valid UTF-8: {error}")))
}

/// Reads an optional NUL-terminated UTF-8 C string (`NULL` maps to `None`).
///
/// # Safety
/// When non-null, `ptr` must point to a valid NUL-terminated byte string for the call's duration.
pub(crate) unsafe fn read_opt_cstr<'a>(ptr: *const c_char, name: &str) -> FfiResult<Option<&'a str>> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: Caller guarantees `ptr` points to a valid NUL-terminated C string.
    unsafe { read_cstr(ptr, name) }.map(Some)
}

/// Reads a byte slice from a raw pointer and length (`NULL` with length 0 yields `&[]`).
///
/// # Safety
/// When `len > 0`, `ptr` must be valid for reads of `len` bytes for the call's duration.
pub(crate) unsafe fn read_slice<'a>(ptr: *const u8, len: usize, name: &str) -> FfiResult<&'a [u8]> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL when length is {len}")));
    }
    // SAFETY: Caller guarantees `ptr` is valid for `len` readable bytes.
    Ok(unsafe { slice::from_raw_parts(ptr, len) })
}

/// Reads an optional byte slice (`NULL` with length 0 maps to `None`; `NULL` with `len > 0` fails).
///
/// # Safety
/// When `ptr` is non-null and `len > 0`, `ptr` must be valid for reads of `len` bytes.
pub(crate) unsafe fn read_opt_slice<'a>(ptr: *const u8, len: usize, name: &str) -> FfiResult<Option<&'a [u8]>> {
    if ptr.is_null() {
        if len == 0 {
            return Ok(None);
        }
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL when length is {len}")));
    }
    // SAFETY: Caller guarantees `ptr` is valid for `len` readable bytes.
    Ok(Some(unsafe { slice::from_raw_parts(ptr, len) }))
}

/// Reads a slice of `u16` values, verifying non-nullness and alignment.
///
/// # Safety
/// When `len > 0`, `ptr` must be valid for reads of `len` `u16` elements for the call's duration.
pub(crate) unsafe fn read_u16_slice<'a>(ptr: *const u16, len: usize, name: &str) -> FfiResult<&'a [u16]> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL when length is {len}")));
    }
    if !ptr.is_aligned() {
        return Err((BOF3_ERR_INVALID_ARGUMENT, format!("{name} must be 2-byte aligned")));
    }
    // SAFETY: `ptr` is non-null, properly aligned, and caller guarantees `len` readable elements.
    Ok(unsafe { slice::from_raw_parts(ptr, len) })
}

/// Borrows an opaque handle pointer as a shared reference.
///
/// # Safety
/// When non-null, `ptr` must point to a live handle of type `T` allocated by this library.
pub(crate) unsafe fn borrow_handle<'a, T>(ptr: *const T, name: &str) -> FfiResult<&'a T> {
    if ptr.is_null() {
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL")));
    }
    // SAFETY: Caller guarantees `ptr` points to a live, properly aligned `T`.
    Ok(unsafe { &*ptr })
}

/// Borrows an opaque handle pointer as an exclusive reference.
///
/// # Safety
/// When non-null, `ptr` must point to a live, unaliased handle of type `T` allocated by this library.
pub(crate) unsafe fn borrow_handle_mut<'a, T>(ptr: *mut T, name: &str) -> FfiResult<&'a mut T> {
    if ptr.is_null() {
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL")));
    }
    // SAFETY: Caller guarantees `ptr` points to a live, exclusive, properly aligned `T`.
    Ok(unsafe { &mut *ptr })
}

/// Writes an output value if `out` is non-null, or returns `BOF3_ERR_NULL_POINTER`.
///
/// # Safety
/// When non-null, `out` must be valid for writes of `T`.
pub(crate) unsafe fn write_out<T>(out: *mut T, value: T, name: &str) -> FfiResult<()> {
    if out.is_null() {
        return Err((BOF3_ERR_NULL_POINTER, format!("{name} must not be NULL")));
    }
    // SAFETY: Caller guarantees `out` is valid for writes of `T`.
    unsafe { out.write(value) };
    Ok(())
}

/// Initialises an out-pointer to `NULL` before fallible work begins.
///
/// # Safety
/// When non-null, `out` must be valid for writes of `*mut T`.
pub(crate) unsafe fn clear_out_ptr<T>(out: *mut *mut T) {
    if !out.is_null() {
        // SAFETY: Caller guarantees `out` is valid for writes when non-null.
        unsafe { out.write(std::ptr::null_mut()) };
    }
}

/// Returns a static NUL-terminated name for `status`.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_status_name(status: Bof3Status) -> *const c_char {
    let name = match status {
        BOF3_OK => c"BOF3_OK",
        BOF3_ERR_NULL_POINTER => c"BOF3_ERR_NULL_POINTER",
        BOF3_ERR_INVALID_ARGUMENT => c"BOF3_ERR_INVALID_ARGUMENT",
        BOF3_ERR_INVALID_UTF8 => c"BOF3_ERR_INVALID_UTF8",
        BOF3_ERR_OUT_OF_RANGE => c"BOF3_ERR_OUT_OF_RANGE",
        BOF3_ERR_NOT_FOUND => c"BOF3_ERR_NOT_FOUND",
        BOF3_ERR_IO => c"BOF3_ERR_IO",
        BOF3_ERR_PARSE => c"BOF3_ERR_PARSE",
        BOF3_ERR_ENCODE => c"BOF3_ERR_ENCODE",
        BOF3_ERR_UNSUPPORTED => c"BOF3_ERR_UNSUPPORTED",
        BOF3_ERR_INTERNAL_PANIC => c"BOF3_ERR_INTERNAL_PANIC",
        _ => c"BOF3_ERR_UNKNOWN",
    };
    name.as_ptr()
}

/// Returns the calling thread's last error message, or `NULL` when none is recorded.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_last_error_message() -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| LAST_ERROR.with(|slot| slot.borrow().as_ref().map_or(std::ptr::null(), |cstr| cstr.as_ptr())))).unwrap_or(std::ptr::null())
}

/// Clears the calling thread's last error message.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_clear_last_error() {
    ffi_void_guard(clear_last_error);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_guard_catches_panics_and_records_error() {
        let status = ffi_guard(|| -> FfiResult<()> {
            panic!("boom across ffi");
        });
        assert_eq!(status, BOF3_ERR_INTERNAL_PANIC);
        let msg_ptr = bof3_last_error_message();
        assert!(!msg_ptr.is_null());
        let msg = unsafe { CStr::from_ptr(msg_ptr) }.to_str().unwrap();
        assert!(msg.contains("boom across ffi"), "unexpected panic message: {msg}");
        bof3_clear_last_error();
        assert!(bof3_last_error_message().is_null());
    }

    #[test]
    fn ffi_void_guard_swallows_panics() {
        bof3_clear_last_error();
        ffi_void_guard(|| panic!("destructor boom"));
        let msg_ptr = bof3_last_error_message();
        assert!(!msg_ptr.is_null());
        let msg = unsafe { CStr::from_ptr(msg_ptr) }.to_str().unwrap();
        assert!(msg.contains("destructor boom"), "unexpected panic message: {msg}");
        bof3_clear_last_error();
    }
}
