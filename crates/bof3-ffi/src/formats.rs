// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Format registry lookups and direct format decoders (`bof3-formats`, `bof3-assets::sprites`).

use std::ffi::{CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::OnceLock;

use bof3_assets::sprites::{self as asset_sprites, Packing};
use bof3_emi::Entry;
use bof3_formats::map::{self, Bundle};
use bof3_formats::{Format, classify, clut, encounter, game_tables, message, sep, vab, vram};

use crate::bytes::{Bof3Bytes, clear_out_bytes, write_out_bytes};
use crate::error::{BOF3_ERR_INVALID_ARGUMENT, BOF3_ERR_NULL_POINTER, BOF3_ERR_PARSE, Bof3Status, ffi_guard, read_opt_cstr, read_slice, read_u16_slice, sanitize_cstring, write_out};

/// Fixed-width format identifier matching `enum bof3_format_id`.
pub type Bof3Format = i32;

pub const BOF3_FORMAT_VRAM_UPLOAD: Bof3Format = 0;
pub const BOF3_FORMAT_CLUT_BLOCK: Bof3Format = 1;
pub const BOF3_FORMAT_VAB_HEADER: Bof3Format = 2;
pub const BOF3_FORMAT_VAB_BODY: Bof3Format = 3;
pub const BOF3_FORMAT_SEP_PACKAGE: Bof3Format = 4;
pub const BOF3_FORMAT_CHARACTER_SPRITES_LZ77: Bof3Format = 5;
pub const BOF3_FORMAT_CHARACTER_SPRITES: Bof3Format = 6;
pub const BOF3_FORMAT_AREA_MESSAGE_TABLE: Bof3Format = 7;
pub const BOF3_FORMAT_AREA_CELL_GRID: Bof3Format = 8;
pub const BOF3_FORMAT_AREA_SCRIPT_TABLE: Bof3Format = 9;
pub const BOF3_FORMAT_BATTLE_SCRIPT_TABLE: Bof3Format = 10;
pub const BOF3_FORMAT_AREA_ACTOR_DEFS_TABLE: Bof3Format = 11;
pub const BOF3_FORMAT_AREA_ENCOUNTER_TABLE: Bof3Format = 12;
pub const BOF3_FORMAT_AREA_MAP_BUNDLE: Bof3Format = 13;
pub const BOF3_FORMAT_AREA_AUX_WINDOW: Bof3Format = 14;
pub const BOF3_FORMAT_SHARED_RESOURCE_TABLE: Bof3Format = 15;
pub const BOF3_FORMAT_CUE_TABLE: Bof3Format = 16;
pub const BOF3_FORMAT_MAGIC_SCRIPT_TABLE: Bof3Format = 17;
pub const BOF3_FORMAT_CODE_IMAGE: Bof3Format = 18;
pub const BOF3_FORMAT_RESERVE: Bof3Format = 19;
pub const BOF3_FORMAT_UNCLASSIFIED: Bof3Format = 20;

pub(crate) fn format_to_id(format: Format) -> Bof3Format {
    match format {
        Format::VramUpload => BOF3_FORMAT_VRAM_UPLOAD,
        Format::Block => BOF3_FORMAT_CLUT_BLOCK,
        Format::VabHeader => BOF3_FORMAT_VAB_HEADER,
        Format::VabBody => BOF3_FORMAT_VAB_BODY,
        Format::SepPackage => BOF3_FORMAT_SEP_PACKAGE,
        Format::CharacterSpritesLz77 => BOF3_FORMAT_CHARACTER_SPRITES_LZ77,
        Format::CharacterSprites => BOF3_FORMAT_CHARACTER_SPRITES,
        Format::AreaMessageTable => BOF3_FORMAT_AREA_MESSAGE_TABLE,
        Format::AreaCellGrid => BOF3_FORMAT_AREA_CELL_GRID,
        Format::AreaScriptTable => BOF3_FORMAT_AREA_SCRIPT_TABLE,
        Format::BattleScriptTable => BOF3_FORMAT_BATTLE_SCRIPT_TABLE,
        Format::AreaActorDefsTable => BOF3_FORMAT_AREA_ACTOR_DEFS_TABLE,
        Format::AreaEncounterTable => BOF3_FORMAT_AREA_ENCOUNTER_TABLE,
        Format::AreaMapBundle => BOF3_FORMAT_AREA_MAP_BUNDLE,
        Format::AreaAuxWindow => BOF3_FORMAT_AREA_AUX_WINDOW,
        Format::SharedResourceTable => BOF3_FORMAT_SHARED_RESOURCE_TABLE,
        Format::CueTable => BOF3_FORMAT_CUE_TABLE,
        Format::MagicScriptTable => BOF3_FORMAT_MAGIC_SCRIPT_TABLE,
        Format::CodeImage => BOF3_FORMAT_CODE_IMAGE,
        Format::Reserve => BOF3_FORMAT_RESERVE,
        Format::Unclassified => BOF3_FORMAT_UNCLASSIFIED,
    }
}

pub(crate) fn format_from_id(id: Bof3Format) -> Option<Format> {
    match id {
        BOF3_FORMAT_VRAM_UPLOAD => Some(Format::VramUpload),
        BOF3_FORMAT_CLUT_BLOCK => Some(Format::Block),
        BOF3_FORMAT_VAB_HEADER => Some(Format::VabHeader),
        BOF3_FORMAT_VAB_BODY => Some(Format::VabBody),
        BOF3_FORMAT_SEP_PACKAGE => Some(Format::SepPackage),
        BOF3_FORMAT_CHARACTER_SPRITES_LZ77 => Some(Format::CharacterSpritesLz77),
        BOF3_FORMAT_CHARACTER_SPRITES => Some(Format::CharacterSprites),
        BOF3_FORMAT_AREA_MESSAGE_TABLE => Some(Format::AreaMessageTable),
        BOF3_FORMAT_AREA_CELL_GRID => Some(Format::AreaCellGrid),
        BOF3_FORMAT_AREA_SCRIPT_TABLE => Some(Format::AreaScriptTable),
        BOF3_FORMAT_BATTLE_SCRIPT_TABLE => Some(Format::BattleScriptTable),
        BOF3_FORMAT_AREA_ACTOR_DEFS_TABLE => Some(Format::AreaActorDefsTable),
        BOF3_FORMAT_AREA_ENCOUNTER_TABLE => Some(Format::AreaEncounterTable),
        BOF3_FORMAT_AREA_MAP_BUNDLE => Some(Format::AreaMapBundle),
        BOF3_FORMAT_AREA_AUX_WINDOW => Some(Format::AreaAuxWindow),
        BOF3_FORMAT_SHARED_RESOURCE_TABLE => Some(Format::SharedResourceTable),
        BOF3_FORMAT_CUE_TABLE => Some(Format::CueTable),
        BOF3_FORMAT_MAGIC_SCRIPT_TABLE => Some(Format::MagicScriptTable),
        BOF3_FORMAT_CODE_IMAGE => Some(Format::CodeImage),
        BOF3_FORMAT_RESERVE => Some(Format::Reserve),
        BOF3_FORMAT_UNCLASSIFIED => Some(Format::Unclassified),
        _ => None,
    }
}

struct FormatStrings {
    name: CString,
    extension: CString,
    asset_type: CString,
}

fn format_strings(format: Format) -> &'static FormatStrings {
    static TABLE: OnceLock<Vec<FormatStrings>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        Format::ALL
            .iter()
            .map(|&fmt| {
                let desc = fmt.describe();
                FormatStrings { name: sanitize_cstring(desc.name), extension: sanitize_cstring(desc.extension), asset_type: sanitize_cstring(desc.asset_type) }
            })
            .collect()
    });
    &table[format as usize]
}

/// Returns the static NUL-terminated display name for `format`, or `NULL` on an unknown id.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_format_name(format: Bof3Format) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| format_from_id(format).map_or(ptr::null(), |fmt| format_strings(fmt).name.as_ptr()))).unwrap_or(ptr::null())
}

/// Returns the static NUL-terminated file extension (without dot) for `format`, or `NULL` on an unknown id.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_format_extension(format: Bof3Format) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| format_from_id(format).map_or(ptr::null(), |fmt| format_strings(fmt).extension.as_ptr()))).unwrap_or(ptr::null())
}

/// Returns the static NUL-terminated asset type name for `format`, or `NULL` on an unknown id.
#[unsafe(no_mangle)]
pub extern "C" fn bof3_format_asset_type(format: Bof3Format) -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| format_from_id(format).map_or(ptr::null(), |fmt| format_strings(fmt).asset_type.as_ptr()))).unwrap_or(ptr::null())
}

/// Classifies an EMI entry from its header fields and payload bytes.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes when `payload_len > 0`; `out_format` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_format_classify(file_type: u16, ram_ptr: u32, payload: *const u8, payload_len: usize, out_format: *mut Bof3Format) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let mut first4 = [0u8; 4];
        let copy = bytes.len().min(4);
        first4[..copy].copy_from_slice(&bytes[..copy]);
        let entry = Entry { size: u32::try_from(bytes.len()).unwrap_or(u32::MAX), ram_ptr, first4: u32::from_le_bytes(first4), file_type, offset: 0 };
        let fmt = classify(&entry, bytes);
        // SAFETY: Caller guarantees `out_format` is writable if non-null.
        unsafe { write_out(out_format, format_to_id(fmt), "out_format") }
    })
}

/// Placement and dimensions of a decoded VRAM texture word grid.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bof3VramWordsInfo {
    pub x: u32,
    pub y: u32,
    pub width: usize,
    pub height: usize,
}

/// Decodes a type-3 VRAM texture upload to a 16 bpp RGBA PNG view.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes when `payload_len > 0`; `out_png` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_vram_decode_png(load_arg: u32, payload: *const u8, payload_len: usize, out_png: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_png` is writable if non-null.
        unsafe { clear_out_bytes(out_png) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let png = vram::texture_view_png(load_arg, bytes).map_err(|error| (BOF3_ERR_PARSE, format!("VRAM PNG decode: {error}")))?;
        // SAFETY: Caller guarantees `out_png` is writable if non-null.
        unsafe { write_out_bytes(out_png, png, "out_png") }
    })
}

/// Decodes a type-3 VRAM texture upload as a 4-bit or 8-bit indexed PNG with the given CLUT row.
///
/// # Safety
/// `payload` and `palette_words` must be readable for their lengths; `out_png` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_vram_decode_indexed_png(
    load_arg: u32,
    payload: *const u8,
    payload_len: usize,
    bits: u32,
    palette_words: *const u16,
    palette_len: usize,
    out_png: *mut Bof3Bytes,
) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_png` is writable if non-null.
        unsafe { clear_out_bytes(out_png) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        // SAFETY: Caller guarantees `palette_words` is readable for `palette_len` u16 values.
        let words = unsafe { read_u16_slice(palette_words, palette_len, "palette_words") }?;
        let png = vram::texture_row_png(load_arg, bytes, bits, words).map_err(|error| (BOF3_ERR_PARSE, format!("VRAM indexed PNG decode: {error}")))?;
        // SAFETY: Caller guarantees `out_png` is writable if non-null.
        unsafe { write_out_bytes(out_png, png, "out_png") }
    })
}

/// Decodes a type-3 VRAM texture upload into a direct 15-bit PS1 TIM image.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes when `payload_len > 0`; `out_tim` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_vram_decode_tim(load_arg: u32, payload: *const u8, payload_len: usize, out_tim: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_tim` is writable if non-null.
        unsafe { clear_out_bytes(out_tim) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let tim = vram::texture_tim_direct(load_arg, bytes).map_err(|error| (BOF3_ERR_PARSE, format!("VRAM TIM decode: {error}")))?;
        // SAFETY: Caller guarantees `out_tim` is writable if non-null.
        unsafe { write_out_bytes(out_tim, tim, "out_tim") }
    })
}

/// Decodes a type-3 VRAM texture upload into its VRAM placement and row-major little-endian 16-bit words.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes; `out_info` and `out_words_le` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_vram_decode_words(load_arg: u32, payload: *const u8, payload_len: usize, out_info: *mut Bof3VramWordsInfo, out_words_le: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_words_le` is writable if non-null.
        unsafe { clear_out_bytes(out_words_le) };
        if out_info.is_null() {
            return Err((BOF3_ERR_NULL_POINTER, "out_info must not be NULL".to_string()));
        }
        if out_words_le.is_null() {
            return Err((BOF3_ERR_NULL_POINTER, "out_words_le must not be NULL".to_string()));
        }
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let grid = vram::texture_words(load_arg, bytes).map_err(|error| (BOF3_ERR_PARSE, format!("VRAM words decode: {error}")))?;
        let info = Bof3VramWordsInfo { x: grid.x, y: grid.y, width: grid.width, height: grid.height };
        let mut raw_le = Vec::with_capacity(grid.words.len() * 2);
        for word in grid.words {
            raw_le.extend_from_slice(&word.to_le_bytes());
        }
        // SAFETY: Both `out_info` and `out_words_le` were validated non-null above.
        unsafe { write_out(out_info, info, "out_info") }?;
        // SAFETY: `out_words_le` was validated non-null above.
        unsafe { write_out_bytes(out_words_le, raw_le, "out_words_le") }
    })
}

/// Decodes a CLUT block into its `psx-clut` JSON representation.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes when `payload_len > 0`; `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_clut_decode_json(payload: *const u8, payload_len: usize, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let json = clut::export(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("CLUT JSON decode: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

/// Decodes a CLUT block into packed RGBA8888 bytes (4 bytes per 16-bit color word).
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes when `payload_len > 0`; `out_rgba` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_clut_decode_rgba(payload: *const u8, payload_len: usize, out_rgba: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_rgba` is writable if non-null.
        unsafe { clear_out_bytes(out_rgba) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let block = clut::block(0, bytes).map_err(|error| (BOF3_ERR_PARSE, format!("CLUT RGBA decode: {error}")))?;
        let rgba: Vec<u8> = block.colors.into_iter().flatten().collect();
        // SAFETY: Caller guarantees `out_rgba` is writable if non-null.
        unsafe { write_out_bytes(out_rgba, rgba, "out_rgba") }
    })
}

/// Decodes an area map bundle (`0x80104000`) into a binary glTF 2.0 (`.glb`) asset.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes; optional `name` must be a valid C string; `out_glb` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_map_decode_glb(payload: *const u8, payload_len: usize, name: *const c_char, out_glb: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_glb` is writable if non-null.
        unsafe { clear_out_bytes(out_glb) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        // SAFETY: Caller guarantees `name` is a valid C string if non-null.
        let mesh_name = unsafe { read_opt_cstr(name, "name") }?.unwrap_or("map");
        let bundle = Bundle::decode(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("map bundle decode: {error}")))?;
        let glb = map::terrain::glb_of_bundle(&bundle, mesh_name, &[map::terrain::cells_node(&bundle)]).ok_or_else(|| (BOF3_ERR_PARSE, "map bundle contains no terrain cells".to_string()))?;
        // SAFETY: Caller guarantees `out_glb` is writable if non-null.
        unsafe { write_out_bytes(out_glb, glb, "out_glb") }
    })
}

/// Decodes an area map bundle (`0x80104000`) into Wavefront OBJ and optional MTL text.
///
/// # Safety
/// `payload` must be readable; optional `mtl_name` must be a valid C string; `out_obj` and optional `out_mtl` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_map_decode_obj(payload: *const u8, payload_len: usize, mtl_name: *const c_char, out_obj: *mut Bof3Bytes, out_mtl: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees out pointers are writable if non-null.
        unsafe { clear_out_bytes(out_obj) };
        // SAFETY: Caller guarantees out pointers are writable if non-null.
        unsafe { clear_out_bytes(out_mtl) };
        if out_obj.is_null() {
            return Err((BOF3_ERR_NULL_POINTER, "out_obj must not be NULL".to_string()));
        }
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        // SAFETY: Caller guarantees `mtl_name` is a valid C string if non-null.
        let mtl_ref = unsafe { read_opt_cstr(mtl_name, "mtl_name") }?.unwrap_or("map.mtl");
        let bundle = Bundle::decode(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("map bundle decode: {error}")))?;
        let terrain = map::terrain::of_bundle(&bundle, mtl_ref);
        // SAFETY: `out_obj` was validated non-null above.
        unsafe { write_out_bytes(out_obj, terrain.obj.into_bytes(), "out_obj") }?;
        if !out_mtl.is_null() {
            // SAFETY: Caller guarantees `out_mtl` is writable when non-null.
            unsafe { write_out_bytes(out_mtl, terrain.mtl.into_bytes(), "out_mtl") }?;
        }
        Ok(())
    })
}

/// Decodes an area map bundle's layout (byte codes, objects and height table) as UTF-8 JSON.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes; `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_map_decode_layout_json(payload: *const u8, payload_len: usize, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let json = map::layout::export(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("map layout decode: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

/// Decodes a VAB header (`.vh`) and body (`.vb`) pair into a SoundFont 2 (`.sf2`) file.
///
/// # Safety
/// `vh` and `vb` must be readable; optional `title` must be a valid C string; `out_sf2` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_vab_decode_sf2(vh: *const u8, vh_len: usize, vb: *const u8, vb_len: usize, title: *const c_char, out_sf2: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_sf2` is writable if non-null.
        unsafe { clear_out_bytes(out_sf2) };
        // SAFETY: Caller guarantees `vh` and `vb` are readable for their lengths.
        let header = unsafe { read_slice(vh, vh_len, "vh") }?;
        let body = unsafe { read_slice(vb, vb_len, "vb") }?;
        // SAFETY: Caller guarantees `title` is a valid C string if non-null.
        let bank_title = unsafe { read_opt_cstr(title, "title") }?.unwrap_or("vab");
        let sf2 = vab::soundfont::export(header, body, bank_title).map_err(|error| (BOF3_ERR_PARSE, format!("VAB SoundFont decode: {error}")))?;
        // SAFETY: Caller guarantees `out_sf2` is writable if non-null.
        unsafe { write_out_bytes(out_sf2, sf2, "out_sf2") }
    })
}

/// Decodes one VAG sample from a VAB header (`.vh`) and body (`.vb`) pair into a 16-bit PCM WAV file.
///
/// # Safety
/// `vh` and `vb` must be readable for their lengths; `out_wav` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_vab_decode_vag_wav(vh: *const u8, vh_len: usize, vb: *const u8, vb_len: usize, vag_index: u32, out_wav: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_wav` is writable if non-null.
        unsafe { clear_out_bytes(out_wav) };
        // SAFETY: Caller guarantees `vh` and `vb` are readable for their lengths.
        let header = unsafe { read_slice(vh, vh_len, "vh") }?;
        let body = unsafe { read_slice(vb, vb_len, "vb") }?;
        let wav = vab::vag::vab_vag_wav(header, body, vag_index).map_err(|error| (BOF3_ERR_PARSE, format!("VAB VAG WAV decode: {error}")))?;
        // SAFETY: Caller guarantees `out_wav` is writable if non-null.
        unsafe { write_out_bytes(out_wav, wav, "out_wav") }
    })
}

/// Decodes one sequence from a SEP package (`.seq`) into a Standard MIDI File (`.mid`).
///
/// # Safety
/// `sep` must be readable for `sep_len` bytes; `out_midi` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_sep_decode_midi(sep_bytes: *const u8, sep_len: usize, seq_index: usize, out_midi: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_midi` is writable if non-null.
        unsafe { clear_out_bytes(out_midi) };
        // SAFETY: Caller guarantees `sep_bytes` is readable for `sep_len` bytes.
        let bytes = unsafe { read_slice(sep_bytes, sep_len, "sep") }?;
        let midi = sep::midi::export(bytes, seq_index).map_err(|error| (BOF3_ERR_PARSE, format!("SEP MIDI decode: {error}")))?;
        // SAFETY: Caller guarantees `out_midi` is writable if non-null.
        unsafe { write_out_bytes(out_midi, midi, "out_midi") }
    })
}

/// Decodes an area message table (`0x80010000`) into UTF-8 JSON.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes; `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_message_decode_json(payload: *const u8, payload_len: usize, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let json = message::table::export(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("message table decode: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

/// Decodes the fixed game tables (`ETC/GAME.EMI` entry 0) into one UTF-8 JSON document.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes; `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_game_tables_decode_json(payload: *const u8, payload_len: usize, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let json = game_tables::open::document(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("game tables decode: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

/// Decodes an area encounter block (`0x800E4000`) into UTF-8 JSON.
///
/// # Safety
/// `payload` must be readable for `payload_len` bytes; `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_encounter_decode_json(payload: *const u8, payload_len: usize, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let json = encounter::open::export(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("encounter block decode: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

/// Unpacks a character sprite payload (raw type 0 or LZ77 type 1). `out_was_lz77` may be `NULL`.
///
/// # Safety
/// `payload` must be readable; `out_sprites` and optional `out_was_lz77` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_sprite_unpack(payload: *const u8, payload_len: usize, out_sprites: *mut Bof3Bytes, out_was_lz77: *mut u8) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_sprites` is writable if non-null.
        unsafe { clear_out_bytes(out_sprites) };
        if !out_was_lz77.is_null() {
            // SAFETY: Caller guarantees `out_was_lz77` is writable if non-null.
            unsafe { out_was_lz77.write(0) };
        }
        // SAFETY: Caller guarantees `payload` is readable for `payload_len` bytes.
        let bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let (packing, sprites) = asset_sprites::unpack(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("sprite unpack: {error}")))?;
        if !out_was_lz77.is_null() {
            // SAFETY: Caller guarantees `out_was_lz77` is writable when non-null.
            unsafe { out_was_lz77.write(u8::from(packing == Packing::Lz77)) };
        }
        // SAFETY: Caller guarantees `out_sprites` is writable if non-null.
        unsafe { write_out_bytes(out_sprites, sprites, "out_sprites") }
    })
}

/// Exports the palettes of a decoded character sprite blob as UTF-8 JSON.
///
/// # Safety
/// `decoded_sprites` must be readable for `len` bytes; `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_sprite_export_palettes_json(decoded_sprites: *const u8, len: usize, out_json: *mut Bof3Bytes) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        // SAFETY: Caller guarantees `decoded_sprites` is readable for `len` bytes.
        let bytes = unsafe { read_slice(decoded_sprites, len, "decoded_sprites") }?;
        let json = asset_sprites::palettes(bytes).map_err(|error| (BOF3_ERR_PARSE, format!("sprite palettes decode: {error}")))?;
        // SAFETY: Caller guarantees `out_json` is writable if non-null.
        unsafe { write_out_bytes(out_json, json, "out_json") }
    })
}

/// Exports one section of a stored character sprite payload as a PNG sprite sheet and Aseprite JSON.
///
/// # Safety
/// `payload` and `executable` must be readable; optional `image_name` must be a valid C string; `out_png` and `out_json` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bof3_sprite_export_sheet(
    payload: *const u8,
    payload_len: usize,
    executable: *const u8,
    executable_len: usize,
    section: usize,
    palette: usize,
    image_name: *const c_char,
    out_png: *mut Bof3Bytes,
    out_json: *mut Bof3Bytes,
) -> Bof3Status {
    ffi_guard(|| {
        // SAFETY: Caller guarantees out pointers are writable if non-null.
        unsafe { clear_out_bytes(out_png) };
        // SAFETY: Caller guarantees out pointers are writable if non-null.
        unsafe { clear_out_bytes(out_json) };
        if out_png.is_null() {
            return Err((BOF3_ERR_NULL_POINTER, "out_png must not be NULL".to_string()));
        }
        if out_json.is_null() {
            return Err((BOF3_ERR_NULL_POINTER, "out_json must not be NULL".to_string()));
        }
        // SAFETY: Caller guarantees `payload` and `executable` are readable.
        let payload_bytes = unsafe { read_slice(payload, payload_len, "payload") }?;
        let exe_bytes = unsafe { read_slice(executable, executable_len, "executable") }?;
        // SAFETY: Caller guarantees `image_name` is a valid C string if non-null.
        let image = unsafe { read_opt_cstr(image_name, "image_name") }?.unwrap_or("sheet.png");
        if exe_bytes.is_empty() {
            return Err((BOF3_ERR_INVALID_ARGUMENT, "executable bytes must not be empty".to_string()));
        }
        let sizes = asset_sprites::sprite_sizes(exe_bytes).map_err(|error| (BOF3_ERR_PARSE, format!("read sprite sizes from executable: {error}")))?;
        let sheet = asset_sprites::sprite_sheet(payload_bytes, section, palette, &sizes, image).map_err(|error| (BOF3_ERR_PARSE, format!("export sprite sheet: {error}")))?;
        // SAFETY: Both out pointers were validated non-null above.
        unsafe { write_out_bytes(out_png, sheet.png, "out_png") }?;
        // SAFETY: Both out pointers were validated non-null above.
        unsafe { write_out_bytes(out_json, sheet.json, "out_json") }
    })
}
