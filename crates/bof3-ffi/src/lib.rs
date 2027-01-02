// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! C11 ABI bindings for the Breath of Fire III disc, EMI, format, catalog and asset decoders.
//!
//! External tools (Python, Blender, C/C++) link against `libbof3_ffi` (`cdylib` or `staticlib`)
//! with `include/bof3_tools.h`. Every exported entry point wraps its work in `catch_unwind`,
//! reports explicit status codes plus a thread-local error message, and returns caller-freed
//! byte buffers released through [`bof3_free_bytes`].

// Pure C11 ABI edge symbols intentionally retain `bof3_` / `Bof3` prefixes for linker safety.
#![allow(clippy::module_name_repetitions)]

use std::ffi::{CStr, c_char};

pub mod assets;
pub mod bytes;
pub mod catalog;
pub mod disc;
pub mod emi;
pub mod error;
pub mod formats;

pub use assets::{
    BOF3_CODEC_EXPORT, BOF3_CODEC_IMPORT, Bof3CodecDirection, Bof3CodecJob, Bof3DerivedItem, Bof3DerivedList, bof3_asset_codec_list_json, bof3_asset_codec_run, bof3_asset_derive,
    bof3_derived_list_count, bof3_derived_list_free, bof3_derived_list_get,
};
pub use bytes::{Bof3Bytes, bof3_free_bytes};
pub use catalog::{
    BOF3_CATALOG_GROUP_AREAS, BOF3_CATALOG_GROUP_AUDIO, BOF3_CATALOG_GROUP_BATTLE, BOF3_CATALOG_GROUP_CHARACTERS, BOF3_CATALOG_GROUP_DATA_TABLES, BOF3_CATALOG_GROUP_ENEMIES,
    BOF3_CATALOG_GROUP_INTERFACE, BOF3_CATALOG_GROUP_OTHER, BOF3_CATALOG_GROUP_TEXT, BOF3_CATALOG_GROUP_UNSORTED, Bof3Catalog, Bof3CatalogBuilder, Bof3CatalogGroup, bof3_catalog_builder_build,
    bof3_catalog_builder_free, bof3_catalog_builder_new, bof3_catalog_builder_scan_archive, bof3_catalog_entry_count, bof3_catalog_free, bof3_catalog_from_disc, bof3_catalog_to_json,
};
pub use disc::{Bof3Disc, Bof3DiscFileInfo, bof3_disc_close, bof3_disc_file_count, bof3_disc_file_info, bof3_disc_open, bof3_disc_read_file, bof3_disc_read_file_at};
pub use emi::{
    BOF3_TEXT_ASCII, BOF3_TEXT_MESSAGE, BOF3_TEXT_NAME, Bof3Emi, Bof3EmiEntryInfo, Bof3EmiPackEntry, Bof3TextEncoding, bof3_emi_close, bof3_emi_entry_count, bof3_emi_entry_info,
    bof3_emi_entry_payload, bof3_emi_entry_payload_view, bof3_emi_manifest_json, bof3_emi_open_bytes, bof3_emi_open_file, bof3_emi_pack, bof3_emi_version, bof3_lz77_decode, bof3_lz77_encode,
    bof3_lzss_decode, bof3_lzss_encode, bof3_text_decode, bof3_text_encode,
};
pub use error::{
    BOF3_ERR_ENCODE, BOF3_ERR_INTERNAL_PANIC, BOF3_ERR_INVALID_ARGUMENT, BOF3_ERR_INVALID_UTF8, BOF3_ERR_IO, BOF3_ERR_NOT_FOUND, BOF3_ERR_NULL_POINTER, BOF3_ERR_OUT_OF_RANGE, BOF3_ERR_PARSE,
    BOF3_ERR_UNSUPPORTED, BOF3_OK, Bof3Status, bof3_clear_last_error, bof3_last_error_message, bof3_status_name,
};
pub use formats::{
    BOF3_FORMAT_AREA_ACTOR_DEFS_TABLE, BOF3_FORMAT_AREA_AUX_WINDOW, BOF3_FORMAT_AREA_CELL_GRID, BOF3_FORMAT_AREA_ENCOUNTER_TABLE, BOF3_FORMAT_AREA_MAP_BUNDLE, BOF3_FORMAT_AREA_MESSAGE_TABLE,
    BOF3_FORMAT_AREA_SCRIPT_TABLE, BOF3_FORMAT_BATTLE_SCRIPT_TABLE, BOF3_FORMAT_CHARACTER_SPRITES, BOF3_FORMAT_CHARACTER_SPRITES_LZ77, BOF3_FORMAT_CLUT_BLOCK, BOF3_FORMAT_CODE_IMAGE,
    BOF3_FORMAT_CUE_TABLE, BOF3_FORMAT_MAGIC_SCRIPT_TABLE, BOF3_FORMAT_RESERVE, BOF3_FORMAT_SEP_PACKAGE, BOF3_FORMAT_SHARED_RESOURCE_TABLE, BOF3_FORMAT_UNCLASSIFIED, BOF3_FORMAT_VAB_BODY,
    BOF3_FORMAT_VAB_HEADER, BOF3_FORMAT_VRAM_UPLOAD, Bof3Format, Bof3VramWordsInfo, bof3_clut_decode_json, bof3_clut_decode_rgba, bof3_encounter_decode_json, bof3_format_asset_type,
    bof3_format_classify, bof3_format_extension, bof3_format_name, bof3_game_tables_decode_json, bof3_map_decode_glb, bof3_map_decode_layout_json, bof3_map_decode_obj, bof3_message_decode_json,
    bof3_sep_decode_midi, bof3_sprite_export_palettes_json, bof3_sprite_export_sheet, bof3_sprite_unpack, bof3_vab_decode_sf2, bof3_vab_decode_vag_wav, bof3_vram_decode_indexed_png,
    bof3_vram_decode_png, bof3_vram_decode_tim, bof3_vram_decode_words,
};

pub const BOF3_ABI_VERSION_MAJOR: u32 = 1;
pub const BOF3_ABI_VERSION_MINOR: u32 = 0;
pub const BOF3_ABI_VERSION_PATCH: u32 = 0;
pub const BOF3_ABI_VERSION: u32 = (BOF3_ABI_VERSION_MAJOR << 16) | (BOF3_ABI_VERSION_MINOR << 8) | BOF3_ABI_VERSION_PATCH;

const CRATE_VERSION_CSTR: &CStr = match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
    Ok(cstr) => cstr,
    Err(_) => panic!("CARGO_PKG_VERSION contains an interior NUL byte"),
};

/// Returns the packed C ABI version: `(major << 16) | (minor << 8) | patch`.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_abi_version() -> u32 {
    BOF3_ABI_VERSION
}

/// Returns the static NUL-terminated crate version string. Caller must not free.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_version_string() -> *const c_char {
    CRATE_VERSION_CSTR.as_ptr()
}
