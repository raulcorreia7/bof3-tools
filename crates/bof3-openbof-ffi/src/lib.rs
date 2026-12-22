//! Thin Rust consumer over the coarse OpenBOF C11 ABI (`openbof/ffi.h`).
//!
//! All canonical native retail format parsing and memory card codecs live in
//! C++23 (`openbof_ffi`). Enable the `live-ffi` feature with either
//! `OPENBOF_FFI_DIR` pointing at the directory containing `libopenbof_ffi.so`
//! or `PKG_CONFIG_PATH` pointing at the directory containing `openbof_ffi.pc`
//! to link and call the live shared library.

pub const ABI_VERSION: u32 = 2;

pub const MEMCARD_SIZE: usize = 131_072;
pub const MEMCARD_FRAME_SIZE: usize = 128;
pub const MEMCARD_BLOCK_SIZE: usize = 8_192;
pub const MEMCARD_SLOT_COUNT: u32 = 15;
pub const MEMCARD_NAME_CAPACITY: usize = 21;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok = 0,
    InvalidArgument = 1,
    InvalidFormat = 2,
    OutOfRange = 3,
    InternalError = 4,
    BufferTooSmall = 5,
    Unknown(i32),
}

impl From<i32> for Status {
    fn from(code: i32) -> Self {
        match code {
            0 => Self::Ok,
            1 => Self::InvalidArgument,
            2 => Self::InvalidFormat,
            3 => Self::OutOfRange,
            4 => Self::InternalError,
            5 => Self::BufferTooSmall,
            other => Self::Unknown(other),
        }
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimMode {
    Indexed4 = 0,
    Indexed8 = 1,
    Direct15 = 2,
    Direct24 = 3,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MemCardSlotInfo {
    pub state: u32,
    pub size: u32,
    pub next_block: u16,
    pub occupied: u8,
    pub reserved: u8,
    pub filename: [u8; MEMCARD_NAME_CAPACITY],
}

impl Default for MemCardSlotInfo {
    fn default() -> Self {
        Self {
            state: 0,
            size: 0,
            next_block: 0,
            occupied: 0,
            reserved: 0,
            filename: [0; MEMCARD_NAME_CAPACITY],
        }
    }
}

impl MemCardSlotInfo {
    /// Returns the NUL-terminated ASCII slot filename as a lossy UTF-8 string.
    pub fn filename_str(&self) -> String {
        let len = self
            .filename
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.filename.len());
        String::from_utf8_lossy(&self.filename[..len]).into_owned()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EmiInfo {
    pub version: u32,
    pub entry_count: u32,
    pub sector_size: u32,
    pub magic: [u8; 9],
}

impl EmiInfo {
    /// Returns the NUL-terminated archive magic string.
    pub fn magic_str(&self) -> String {
        let len = self
            .magic
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.magic.len());
        String::from_utf8_lossy(&self.magic[..len]).into_owned()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EmiEntryInfo {
    pub offset: u64,
    pub size: u32,
    pub ram_ptr: u32,
    pub first_word: u32,
    pub file_type: u16,
    pub table_unknown: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TimInfo {
    pub mode: u32,
    pub flags: u32,
    pub has_clut: u8,
    pub reserved: [u8; 3],
    pub clut_x: u16,
    pub clut_y: u16,
    pub clut_width_words: u16,
    pub clut_height: u16,
    pub image_x: u16,
    pub image_y: u16,
    pub image_width_words: u16,
    pub image_height: u16,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VabInfo {
    pub version: u32,
    pub id: u32,
    pub bank_bytes: u32,
    pub header_bytes: u32,
    pub body_bytes: u32,
    pub program_blocks: u32,
    pub tone_count: u32,
    pub sample_count: u32,
    pub adpcm_frames: u32,
}

#[cfg(feature = "live-ffi")]
mod sys {
    use super::{
        EmiEntryInfo, EmiInfo, MemCardSlotInfo, TimInfo, VabInfo,
    };

    unsafe extern "C" {
        pub fn openbof_ffi_abi_version() -> u32;
        pub fn openbof_memcard_frame_checksum(
            frame: *const u8,
            frame_len: usize,
            out_checksum: *mut u8,
        ) -> i32;
        pub fn openbof_memcard_validate(
            card: *const u8,
            card_len: usize,
            out_valid: *mut u8,
        ) -> i32;
        pub fn openbof_memcard_format_blank(out_card: *mut u8, card_len: usize) -> i32;
        pub fn openbof_memcard_read_slot(
            card: *const u8,
            card_len: usize,
            slot: u32,
            out_info: *mut MemCardSlotInfo,
            out_data: *mut u8,
            data_len: usize,
        ) -> i32;
        pub fn openbof_memcard_write_slot(
            card: *mut u8,
            card_len: usize,
            slot: u32,
            filename: *const core::ffi::c_char,
            data: *const u8,
            data_len: usize,
        ) -> i32;
        pub fn openbof_emi_inspect(
            bytes: *const u8,
            len: usize,
            out_info: *mut EmiInfo,
        ) -> i32;
        pub fn openbof_emi_entry_info(
            bytes: *const u8,
            len: usize,
            index: u32,
            out_entry: *mut EmiEntryInfo,
        ) -> i32;
        pub fn openbof_emi_extract_entry(
            bytes: *const u8,
            len: usize,
            index: u32,
            out_buf: *mut u8,
            buf_cap: usize,
            out_written: *mut usize,
        ) -> i32;
        pub fn openbof_tim_inspect(
            bytes: *const u8,
            len: usize,
            out_info: *mut TimInfo,
        ) -> i32;
        pub fn openbof_tim_decode_rgba8(
            bytes: *const u8,
            len: usize,
            clut_row: u32,
            out_rgba: *mut u8,
            rgba_cap: usize,
            out_width: *mut u32,
            out_height: *mut u32,
        ) -> i32;
        pub fn openbof_vab_inspect(
            vh_bytes: *const u8,
            vh_len: usize,
            vb_bytes: *const u8,
            vb_len: usize,
            out_info: *mut VabInfo,
        ) -> i32;
        pub fn openbof_vab_sample_info(
            vh_bytes: *const u8,
            vh_len: usize,
            vb_bytes: *const u8,
            vb_len: usize,
            sample_index: u32,
            out_offset: *mut u64,
            out_bytes: *mut u32,
        ) -> i32;
        pub fn openbof_vab_decode_sample_pcm16(
            vh_bytes: *const u8,
            vh_len: usize,
            vb_bytes: *const u8,
            vb_len: usize,
            sample_index: u32,
            out_pcm: *mut i16,
            pcm_cap_samples: usize,
            out_samples: *mut usize,
        ) -> i32;
    }
}

#[cfg(feature = "live-ffi")]
fn status_result<T>(code: i32, value: T) -> Result<T, Status> {
    match Status::from(code) {
        Status::Ok => Ok(value),
        err => Err(err),
    }
}

#[cfg(feature = "live-ffi")]
pub fn abi_version() -> u32 {
    unsafe { sys::openbof_ffi_abi_version() }
}

#[cfg(feature = "live-ffi")]
pub fn memcard_frame_checksum(frame: &[u8]) -> Result<u8, Status> {
    let mut checksum = 0u8;
    let code = unsafe {
        sys::openbof_memcard_frame_checksum(frame.as_ptr(), frame.len(), &mut checksum)
    };
    status_result(code, checksum)
}

#[cfg(feature = "live-ffi")]
pub fn memcard_validate(card: &[u8]) -> Result<bool, Status> {
    let mut valid = 0u8;
    let code = unsafe { sys::openbof_memcard_validate(card.as_ptr(), card.len(), &mut valid) };
    status_result(code, valid != 0)
}

#[cfg(feature = "live-ffi")]
pub fn memcard_format_blank(out_card: &mut [u8]) -> Result<(), Status> {
    let code = unsafe { sys::openbof_memcard_format_blank(out_card.as_mut_ptr(), out_card.len()) };
    status_result(code, ())
}

#[cfg(feature = "live-ffi")]
pub fn memcard_read_slot(
    card: &[u8],
    slot: u32,
    out_data: Option<&mut [u8]>,
) -> Result<MemCardSlotInfo, Status> {
    let mut info = MemCardSlotInfo::default();
    let (data_ptr, data_len) = match out_data {
        Some(buf) => (buf.as_mut_ptr(), buf.len()),
        None => (core::ptr::null_mut(), 0),
    };
    let code = unsafe {
        sys::openbof_memcard_read_slot(
            card.as_ptr(),
            card.len(),
            slot,
            &mut info,
            data_ptr,
            data_len,
        )
    };
    status_result(code, info)
}

#[cfg(feature = "live-ffi")]
pub fn memcard_write_slot(
    card: &mut [u8],
    slot: u32,
    filename: &str,
    data: Option<&[u8]>,
) -> Result<(), Status> {
    let c_name = std::ffi::CString::new(filename).map_err(|_| Status::InvalidArgument)?;
    let (data_ptr, data_len) = match data {
        Some(buf) => (buf.as_ptr(), buf.len()),
        None => (core::ptr::null(), 0),
    };
    let code = unsafe {
        sys::openbof_memcard_write_slot(
            card.as_mut_ptr(),
            card.len(),
            slot,
            c_name.as_ptr(),
            data_ptr,
            data_len,
        )
    };
    status_result(code, ())
}

#[cfg(feature = "live-ffi")]
pub fn emi_inspect(bytes: &[u8]) -> Result<EmiInfo, Status> {
    let mut info = EmiInfo::default();
    let code = unsafe { sys::openbof_emi_inspect(bytes.as_ptr(), bytes.len(), &mut info) };
    status_result(code, info)
}

#[cfg(feature = "live-ffi")]
pub fn emi_entry_info(bytes: &[u8], index: u32) -> Result<EmiEntryInfo, Status> {
    let mut entry = EmiEntryInfo::default();
    let code = unsafe { sys::openbof_emi_entry_info(bytes.as_ptr(), bytes.len(), index, &mut entry) };
    status_result(code, entry)
}

#[cfg(feature = "live-ffi")]
pub fn emi_extract_entry(bytes: &[u8], index: u32) -> Result<Vec<u8>, Status> {
    let mut needed = 0usize;
    let query_code = unsafe {
        sys::openbof_emi_extract_entry(
            bytes.as_ptr(),
            bytes.len(),
            index,
            core::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    status_result(query_code, ())?;
    if needed == 0 {
        return Ok(Vec::new());
    }

    let mut buf = vec![0u8; needed];
    let mut written = 0usize;
    let code = unsafe {
        sys::openbof_emi_extract_entry(
            bytes.as_ptr(),
            bytes.len(),
            index,
            buf.as_mut_ptr(),
            buf.len(),
            &mut written,
        )
    };
    status_result(code, ())?;
    buf.truncate(written);
    Ok(buf)
}

#[cfg(feature = "live-ffi")]
pub fn tim_inspect(bytes: &[u8]) -> Result<TimInfo, Status> {
    let mut info = TimInfo::default();
    let code = unsafe { sys::openbof_tim_inspect(bytes.as_ptr(), bytes.len(), &mut info) };
    status_result(code, info)
}

#[cfg(feature = "live-ffi")]
pub fn tim_decode_rgba8(bytes: &[u8], clut_row: u32) -> Result<(u32, u32, Vec<u8>), Status> {
    let mut width = 0u32;
    let mut height = 0u32;
    let query_code = unsafe {
        sys::openbof_tim_decode_rgba8(
            bytes.as_ptr(),
            bytes.len(),
            clut_row,
            core::ptr::null_mut(),
            0,
            &mut width,
            &mut height,
        )
    };
    status_result(query_code, ())?;

    let byte_len = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(Status::InvalidFormat)?;
    let mut rgba = vec![0u8; byte_len];
    let code = unsafe {
        sys::openbof_tim_decode_rgba8(
            bytes.as_ptr(),
            bytes.len(),
            clut_row,
            rgba.as_mut_ptr(),
            rgba.len(),
            &mut width,
            &mut height,
        )
    };
    status_result(code, (width, height, rgba))
}

#[cfg(feature = "live-ffi")]
pub fn vab_inspect(vh_bytes: &[u8], vb_bytes: &[u8]) -> Result<VabInfo, Status> {
    let mut info = VabInfo::default();
    let code = unsafe {
        sys::openbof_vab_inspect(
            vh_bytes.as_ptr(),
            vh_bytes.len(),
            vb_bytes.as_ptr(),
            vb_bytes.len(),
            &mut info,
        )
    };
    status_result(code, info)
}

#[cfg(feature = "live-ffi")]
pub fn vab_sample_info(
    vh_bytes: &[u8],
    vb_bytes: &[u8],
    sample_index: u32,
) -> Result<(u64, u32), Status> {
    let mut offset = 0u64;
    let mut size = 0u32;
    let code = unsafe {
        sys::openbof_vab_sample_info(
            vh_bytes.as_ptr(),
            vh_bytes.len(),
            vb_bytes.as_ptr(),
            vb_bytes.len(),
            sample_index,
            &mut offset,
            &mut size,
        )
    };
    status_result(code, (offset, size))
}

#[cfg(feature = "live-ffi")]
pub fn vab_decode_sample_pcm16(
    vh_bytes: &[u8],
    vb_bytes: &[u8],
    sample_index: u32,
) -> Result<Vec<i16>, Status> {
    let mut needed = 0usize;
    let query_code = unsafe {
        sys::openbof_vab_decode_sample_pcm16(
            vh_bytes.as_ptr(),
            vh_bytes.len(),
            vb_bytes.as_ptr(),
            vb_bytes.len(),
            sample_index,
            core::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    status_result(query_code, ())?;
    if needed == 0 {
        return Ok(Vec::new());
    }

    let mut pcm = vec![0i16; needed];
    let mut written = 0usize;
    let code = unsafe {
        sys::openbof_vab_decode_sample_pcm16(
            vh_bytes.as_ptr(),
            vh_bytes.len(),
            vb_bytes.as_ptr(),
            vb_bytes.len(),
            sample_index,
            pcm.as_mut_ptr(),
            pcm.len(),
            &mut written,
        )
    };
    status_result(code, ())?;
    pcm.truncate(written);
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_and_helpers_match_c_abi() {
        assert_eq!(ABI_VERSION, 2);
        assert_eq!(MEMCARD_SIZE, 131_072);
        assert_eq!(MEMCARD_FRAME_SIZE, 128);
        assert_eq!(MEMCARD_BLOCK_SIZE, 8_192);
        assert_eq!(MEMCARD_SLOT_COUNT, 15);
        assert_eq!(Status::from(0), Status::Ok);
        assert_eq!(Status::from(2), Status::InvalidFormat);
        assert_eq!(Status::from(5), Status::BufferTooSmall);
        let mut info = MemCardSlotInfo::default();
        info.filename[..4].copy_from_slice(b"TEST");
        assert_eq!(info.filename_str(), "TEST");
    }
}
