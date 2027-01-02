// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Caller-freed byte buffers returned across the C ABI.

use std::ptr;

use crate::error::{FfiResult, ffi_void_guard, write_out};

/// Heap buffer allocated by `bof3-ffi`; callers release it with [`bof3_free_bytes`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3Bytes {
    pub data: *mut u8,
    pub len: usize,
}

impl Bof3Bytes {
    /// An empty buffer whose pointer is `NULL`.
    pub const fn empty() -> Self {
        Self { data: ptr::null_mut(), len: 0 }
    }

    /// Converts a `Vec<u8>` into a C-owned exact-capacity boxed slice buffer.
    pub(crate) fn from_vec(vec: Vec<u8>) -> Self {
        if vec.is_empty() {
            return Self::empty();
        }
        let boxed: Box<[u8]> = vec.into_boxed_slice();
        let len = boxed.len();
        let data = Box::into_raw(boxed).cast::<u8>();
        Self { data, len }
    }
}

/// Initialises an out-buffer to `{ NULL, 0 }` before fallible work begins.
///
/// # Safety
/// When non-null, `out` must be valid for writes of [`Bof3Bytes`].
pub(crate) unsafe fn clear_out_bytes(out: *mut Bof3Bytes) {
    if !out.is_null() {
        // SAFETY: Caller guarantees `out` is valid for writes when non-null.
        unsafe { out.write(Bof3Bytes::empty()) };
    }
}

/// Writes `vec` into `out` as a caller-owned buffer.
///
/// # Safety
/// When non-null, `out` must be valid for writes of [`Bof3Bytes`].
pub(crate) unsafe fn write_out_bytes(out: *mut Bof3Bytes, vec: Vec<u8>, name: &str) -> FfiResult<()> {
    // SAFETY: Caller guarantees `out` is valid for writes when non-null.
    unsafe { write_out(out, Bof3Bytes::from_vec(vec), name) }
}

/// Releases a buffer allocated by this library and zeroes its fields.
///
/// Passing `NULL`, an empty buffer, or an already-freed buffer is a safe no-op.
///
/// # Safety
/// If `bytes` is non-null, it must point to a valid [`Bof3Bytes`] produced by this library (or zeroed).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_free_bytes(bytes: *mut Bof3Bytes) {
    ffi_void_guard(|| {
        if bytes.is_null() {
            return;
        }
        // SAFETY: Caller guarantees `bytes` points to a readable and writable `Bof3Bytes`.
        let slot = unsafe { &mut *bytes };
        let data = slot.data;
        let len = slot.len;
        slot.data = ptr::null_mut();
        slot.len = 0;
        if !data.is_null() && len > 0 {
            // SAFETY: `(data, len)` was created by `Bof3Bytes::from_vec` via `Box<[u8]>::into_raw`.
            let slice = ptr::slice_from_raw_parts_mut(data, len);
            unsafe { drop(Box::from_raw(slice)) };
        }
    });
}
