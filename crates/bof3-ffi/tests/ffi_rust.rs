// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Comprehensive Rust-side FFI integration tests covering all C ABI entry points and error paths.

use std::ffi::{CStr, CString, c_char};
use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::slice;

use bof3_emi::fixtures::archive_at;
use bof3_emi::{TYPE_SEP, TYPE_VAB_BODY, TYPE_VAB_HEADER, TYPE_VRAM};
use bof3_ffi::*;
use bof3_formats::Format;
use bof3_formats::map::{Bundle, Cell, ListRecord, Object, RecordCell, TileQuad, TileRect};
use bof3_formats::message::table as msg_table;
use psx_formats::fixtures::{tiny_bank, tiny_sep};

const VRAM_LOAD_ARG: u32 = (22 << 24) | (8 << 16) | (1 << 8);
const CLUT_LOAD_ARG: u32 = 0x8003_3800;
const MAP_LOAD_ARG: u32 = 0x8010_4000;
const MSG_LOAD_ARG: u32 = 0x8001_0000;

fn out_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test output dir");
    dir
}

fn synthetic_vram_sheet() -> Vec<u8> {
    (0..2 * 1024u16).flat_map(|word| word.wrapping_mul(7).to_le_bytes()).collect()
}

fn synthetic_clut_block() -> Vec<u8> {
    (0..16u16).flat_map(|i| (0x8000 | (i << 10) | (i << 5) | i).to_le_bytes()).collect()
}

fn synthetic_map_bundle() -> Vec<u8> {
    let mut rects: [Vec<TileRect>; 4] = Default::default();
    rects[0].push(TileRect { u: 1, v: 2, du: 3, dv: 4 });
    let mut quads: [Vec<TileQuad>; 4] = Default::default();
    quads[1].push(TileQuad { uvs: [[1, 2], [3, 4], [5, 6], [7, 8]] });
    Bundle {
        width: 2,
        height: 2,
        colour: [0x1234, 0x5678],
        scroll_seat: 9,
        cells: vec![Cell { heights: [1, 2, 3, 4] }, Cell { heights: [-1, -2, -3, -4] }, Cell { heights: [0, 0, 0, 0] }, Cell { heights: [5, 6, 7, 8] }],
        codes: vec![1, 2, 3, 4],
        grid: vec![0, 1, 2, 3],
        records: vec![0x0000_0001, 0x0000_0002],
        rects,
        quads,
        list_a: vec![ListRecord { opcode: 1, head: [2, 3], operands: vec![4] }],
        list_b: vec![ListRecord { opcode: 5, head: [6, 7], operands: vec![] }],
        objects: vec![Object { tag: 0x1234, words: vec![0x5678] }],
        cells_24: vec![RecordCell { y: 1, x: 2, records: vec![ListRecord { opcode: 9, head: [0, 0], operands: vec![] }] }],
        heights: Some(vec![1, 2, 3, 4]),
        reserved: [0, 0, 0, 0, 0],
    }
    .encode()
}

fn synthetic_message_table() -> Vec<u8> {
    let first = bof3_emi::text::codec::encode(bof3_emi::text::codec::Encoding::Message, "Hello{END}").unwrap();
    let second = bof3_emi::text::codec::encode(bof3_emi::text::codec::Encoding::Message, "Ryu{END}").unwrap();
    let table = msg_table::Table { messages: vec![first, second], slots: vec![Some(0), Some(1)] };
    msg_table::build(&table).unwrap()
}

fn synthetic_emi_archive() -> Vec<u8> {
    let (vh, vb) = tiny_bank();
    let sep = tiny_sep();
    let clut = synthetic_clut_block();
    let vram = synthetic_vram_sheet();
    let map = synthetic_map_bundle();
    let msg = synthetic_message_table();
    archive_at(&[
        (TYPE_VAB_HEADER, 0x8010_0000, &vh),
        (TYPE_VAB_BODY, 0x8010_0000, &vb),
        (TYPE_SEP, 0, &sep),
        (0, CLUT_LOAD_ARG, &clut),
        (TYPE_VRAM, VRAM_LOAD_ARG, &vram),
        (0, MAP_LOAD_ARG, &map),
        (0, MSG_LOAD_ARG, &msg),
    ])
}

unsafe fn bytes_to_vec(buf: &Bof3Bytes) -> Vec<u8> {
    if buf.len == 0 {
        return Vec::new();
    }
    assert!(!buf.data.is_null());
    unsafe { slice::from_raw_parts(buf.data, buf.len) }.to_vec()
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    assert!(!ptr.is_null());
    unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_string()
}

#[test]
fn abi_version_status_names_and_null_error_handling() {
    assert_eq!(bof3_abi_version(), BOF3_ABI_VERSION);
    let version = unsafe { cstr_to_string(bof3_version_string()) };
    assert_eq!(version, env!("CARGO_PKG_VERSION"));

    assert_eq!(unsafe { cstr_to_string(bof3_status_name(BOF3_OK)) }, "BOF3_OK");
    assert_eq!(unsafe { cstr_to_string(bof3_status_name(BOF3_ERR_NULL_POINTER)) }, "BOF3_ERR_NULL_POINTER");
    assert_eq!(unsafe { cstr_to_string(bof3_status_name(BOF3_ERR_INTERNAL_PANIC)) }, "BOF3_ERR_INTERNAL_PANIC");
    assert_eq!(unsafe { cstr_to_string(bof3_status_name(9999)) }, "BOF3_ERR_UNKNOWN");

    // NULL free / close calls are safe no-ops.
    unsafe {
        bof3_free_bytes(ptr::null_mut());
        let mut empty = Bof3Bytes::empty();
        bof3_free_bytes(&mut empty);
        bof3_disc_close(ptr::null_mut());
        bof3_emi_close(ptr::null_mut());
        bof3_derived_list_free(ptr::null_mut());
        bof3_catalog_builder_free(ptr::null_mut());
        bof3_catalog_free(ptr::null_mut());
    }

    // Null pointer error populates thread-local message and clears on success.
    let status = unsafe { bof3_emi_open_bytes(ptr::null(), 16, ptr::null_mut()) };
    assert_eq!(status, BOF3_ERR_NULL_POINTER);
    let err = unsafe { cstr_to_string(bof3_last_error_message()) };
    assert!(!err.is_empty());

    bof3_clear_last_error();
    assert!(bof3_last_error_message().is_null());
}

#[test]
fn emi_open_inspect_manifest_pack_and_codecs() {
    let raw = synthetic_emi_archive();
    let mut emi: *mut Bof3Emi = ptr::null_mut();
    assert_eq!(unsafe { bof3_emi_open_bytes(raw.as_ptr(), raw.len(), &mut emi) }, BOF3_OK);
    assert!(!emi.is_null());

    let mut version = 99u32;
    assert_eq!(unsafe { bof3_emi_version(emi, &mut version) }, BOF3_OK);
    assert_eq!(version, 0);

    let mut count = 0usize;
    assert_eq!(unsafe { bof3_emi_entry_count(emi, &mut count) }, BOF3_OK);
    assert_eq!(count, 7);

    let expected_formats =
        [BOF3_FORMAT_VAB_HEADER, BOF3_FORMAT_VAB_BODY, BOF3_FORMAT_SEP_PACKAGE, BOF3_FORMAT_CLUT_BLOCK, BOF3_FORMAT_VRAM_UPLOAD, BOF3_FORMAT_AREA_MAP_BUNDLE, BOF3_FORMAT_AREA_MESSAGE_TABLE];
    for (idx, &expected) in expected_formats.iter().enumerate() {
        let mut info = Bof3EmiEntryInfo { size: 0, ram_ptr: 0, first_word: 0, file_type: 0, offset: 0, format: -1 };
        assert_eq!(unsafe { bof3_emi_entry_info(emi, idx, &mut info) }, BOF3_OK);
        assert_eq!(info.format, expected, "entry {idx} format mismatch");

        let mut payload = Bof3Bytes::empty();
        assert_eq!(unsafe { bof3_emi_entry_payload(emi, idx, &mut payload) }, BOF3_OK);
        let mut view_ptr: *const u8 = ptr::null();
        let mut view_len = 0usize;
        assert_eq!(unsafe { bof3_emi_entry_payload_view(emi, idx, &mut view_ptr, &mut view_len) }, BOF3_OK);
        assert_eq!(payload.len, view_len);
        assert_eq!(payload.len, info.size as usize);
        let owned = unsafe { bytes_to_vec(&payload) };
        let viewed = unsafe { slice::from_raw_parts(view_ptr, view_len) };
        assert_eq!(owned.as_slice(), viewed);
        unsafe {
            bof3_free_bytes(&mut payload);
            assert!(payload.data.is_null());
            assert_eq!(payload.len, 0);
            // Second free is a safe no-op.
            bof3_free_bytes(&mut payload);
        }
    }

    // Out of range check.
    let mut oob = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_emi_entry_payload(emi, 99, &mut oob) }, BOF3_ERR_OUT_OF_RANGE);
    assert!(oob.data.is_null());

    // Manifest JSON.
    let mut manifest = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_emi_manifest_json(emi, 1, &mut manifest) }, BOF3_OK);
    let manifest_str = String::from_utf8(unsafe { bytes_to_vec(&manifest) }).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&manifest_str).unwrap();
    assert_eq!(parsed["entries"].as_array().unwrap().len(), 7);
    unsafe { bof3_free_bytes(&mut manifest) };

    // Pack round-trip.
    let clut = synthetic_clut_block();
    let pack_entries = [Bof3EmiPackEntry { data: clut.as_ptr(), len: clut.len(), file_type: 0, ram_ptr: CLUT_LOAD_ARG }];
    let mut packed = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_emi_pack(1, pack_entries.as_ptr(), pack_entries.len(), &mut packed) }, BOF3_OK);
    let mut reparsed: *mut Bof3Emi = ptr::null_mut();
    assert_eq!(unsafe { bof3_emi_open_bytes(packed.data, packed.len, &mut reparsed) }, BOF3_OK);
    let mut reparsed_ver = 0u32;
    assert_eq!(unsafe { bof3_emi_version(reparsed, &mut reparsed_ver) }, BOF3_OK);
    assert_eq!(reparsed_ver, 1);

    unsafe {
        bof3_emi_close(reparsed);
        bof3_free_bytes(&mut packed);
        bof3_emi_close(emi);
    }

    // LZ77 & LZSS round-trips.
    let sample: Vec<u8> = b"Breath of Fire III ".repeat(12);
    let mut lz77_enc = Bof3Bytes::empty();
    let mut lz77_dec = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_lz77_encode(sample.as_ptr(), sample.len(), &mut lz77_enc) }, BOF3_OK);
    assert_eq!(unsafe { bof3_lz77_decode(lz77_enc.data, lz77_enc.len, &mut lz77_dec) }, BOF3_OK);
    assert_eq!(unsafe { bytes_to_vec(&lz77_dec) }, sample);
    unsafe {
        bof3_free_bytes(&mut lz77_enc);
        bof3_free_bytes(&mut lz77_dec);
    }

    let mut lzss_enc = Bof3Bytes::empty();
    let mut lzss_dec = Bof3Bytes::empty();
    let mut consumed = 0usize;
    assert_eq!(unsafe { bof3_lzss_encode(sample.as_ptr(), sample.len(), &mut lzss_enc) }, BOF3_OK);
    assert_eq!(unsafe { bof3_lzss_decode(lzss_enc.data, lzss_enc.len, sample.len(), &mut lzss_dec, &mut consumed) }, BOF3_OK);
    assert_eq!(consumed, lzss_enc.len);
    assert_eq!(unsafe { bytes_to_vec(&lzss_dec) }, sample);
    unsafe {
        bof3_free_bytes(&mut lzss_enc);
        bof3_free_bytes(&mut lzss_dec);
    }

    // Text codec round-trip and invalid encoding check.
    let text = b"Ryu(s){END}";
    let mut encoded = Bof3Bytes::empty();
    let mut decoded = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_text_encode(BOF3_TEXT_MESSAGE, text.as_ptr(), text.len(), &mut encoded) }, BOF3_OK);
    assert_eq!(unsafe { bof3_text_decode(BOF3_TEXT_MESSAGE, encoded.data, encoded.len, &mut decoded) }, BOF3_OK);
    assert_eq!(unsafe { bytes_to_vec(&decoded) }, text);
    assert_eq!(unsafe { bof3_text_decode(99, encoded.data, encoded.len, &mut decoded) }, BOF3_ERR_INVALID_ARGUMENT);
    unsafe {
        bof3_free_bytes(&mut encoded);
        bof3_free_bytes(&mut decoded);
    }
}

#[test]
fn format_decoders_and_asset_codecs_and_derive() {
    // Format registry lookups cover every format id and reject invalid ids.
    for id in 0..(Format::ALL.len() as Bof3Format) {
        assert!(!bof3_format_name(id).is_null());
        assert!(!bof3_format_extension(id).is_null());
        assert!(!bof3_format_asset_type(id).is_null());
    }
    assert!(bof3_format_name(-1).is_null());
    assert!(bof3_format_extension(999).is_null());
    assert!(bof3_format_asset_type(999).is_null());

    // Classify VRAM upload.
    let vram = synthetic_vram_sheet();
    let mut fmt: Bof3Format = -1;
    assert_eq!(unsafe { bof3_format_classify(TYPE_VRAM, VRAM_LOAD_ARG, vram.as_ptr(), vram.len(), &mut fmt) }, BOF3_OK);
    assert_eq!(fmt, BOF3_FORMAT_VRAM_UPLOAD);

    // VRAM PNG, indexed PNG, TIM, words.
    let mut png = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_vram_decode_png(VRAM_LOAD_ARG, vram.as_ptr(), vram.len(), &mut png) }, BOF3_OK);
    assert_eq!(&unsafe { bytes_to_vec(&png) }[..8], b"\x89PNG\r\n\x1a\n");
    unsafe { bof3_free_bytes(&mut png) };

    let pal_words: Vec<u16> = (0..16u16).map(|i| 0x8000 | i).collect();
    let mut idx_png = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_vram_decode_indexed_png(VRAM_LOAD_ARG, vram.as_ptr(), vram.len(), 4, pal_words.as_ptr(), pal_words.len(), &mut idx_png) }, BOF3_OK);
    assert_eq!(&unsafe { bytes_to_vec(&idx_png) }[..8], b"\x89PNG\r\n\x1a\n");
    unsafe { bof3_free_bytes(&mut idx_png) };

    let mut tim = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_vram_decode_tim(VRAM_LOAD_ARG, vram.as_ptr(), vram.len(), &mut tim) }, BOF3_OK);
    assert_eq!(&unsafe { bytes_to_vec(&tim) }[..4], &[0x10, 0x00, 0x00, 0x00]);
    unsafe { bof3_free_bytes(&mut tim) };

    let mut words_info = Bof3VramWordsInfo { x: 0, y: 0, width: 0, height: 0 };
    let mut words_le = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_vram_decode_words(VRAM_LOAD_ARG, vram.as_ptr(), vram.len(), &mut words_info, &mut words_le) }, BOF3_OK);
    assert_eq!((words_info.x, words_info.y, words_info.width, words_info.height), (704, 256, 32, 64));
    assert_eq!(words_le.len, 32 * 64 * 2);
    unsafe { bof3_free_bytes(&mut words_le) };

    // CLUT JSON and RGBA.
    let clut = synthetic_clut_block();
    let mut clut_json = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_clut_decode_json(clut.as_ptr(), clut.len(), &mut clut_json) }, BOF3_OK);
    let clut_text = String::from_utf8(unsafe { bytes_to_vec(&clut_json) }).unwrap();
    assert!(clut_text.contains("\"psx-clut\""));

    let mut clut_rgba = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_clut_decode_rgba(clut.as_ptr(), clut.len(), &mut clut_rgba) }, BOF3_OK);
    assert_eq!(clut_rgba.len, 16 * 4);
    unsafe { bof3_free_bytes(&mut clut_rgba) };

    // Map GLB, OBJ/MTL, layout JSON.
    let map = synthetic_map_bundle();
    let map_name = CString::new("area_test").unwrap();
    let mut glb = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_map_decode_glb(map.as_ptr(), map.len(), map_name.as_ptr(), &mut glb) }, BOF3_OK);
    assert_eq!(&unsafe { bytes_to_vec(&glb) }[..4], b"glTF");
    unsafe { bof3_free_bytes(&mut glb) };

    let mut obj = Bof3Bytes::empty();
    let mut mtl = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_map_decode_obj(map.as_ptr(), map.len(), ptr::null(), &mut obj, &mut mtl) }, BOF3_OK);
    let obj_text = String::from_utf8(unsafe { bytes_to_vec(&obj) }).unwrap();
    assert!(obj_text.contains("mtllib map.mtl") && obj_text.contains("v "));
    let mtl_text = String::from_utf8(unsafe { bytes_to_vec(&mtl) }).unwrap();
    assert!(mtl_text.contains("newmtl page0"));
    unsafe {
        bof3_free_bytes(&mut obj);
        bof3_free_bytes(&mut mtl);
    }

    let mut layout = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_map_decode_layout_json(map.as_ptr(), map.len(), &mut layout) }, BOF3_OK);
    let layout_val: serde_json::Value = serde_json::from_slice(&unsafe { bytes_to_vec(&layout) }).unwrap();
    assert_eq!(layout_val["width"], 2);
    assert_eq!(layout_val["height"], 2);
    unsafe { bof3_free_bytes(&mut layout) };

    // Audio: VAB -> SF2, VAB -> WAV, SEP -> MIDI.
    let (vh, vb) = tiny_bank();
    let mut sf2 = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_vab_decode_sf2(vh.as_ptr(), vh.len(), vb.as_ptr(), vb.len(), ptr::null(), &mut sf2) }, BOF3_OK);
    let sf2_bytes = unsafe { bytes_to_vec(&sf2) };
    assert_eq!(&sf2_bytes[..4], b"RIFF");
    assert_eq!(&sf2_bytes[8..12], b"sfbk");
    unsafe { bof3_free_bytes(&mut sf2) };

    let mut wav = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_vab_decode_vag_wav(vh.as_ptr(), vh.len(), vb.as_ptr(), vb.len(), 1, &mut wav) }, BOF3_OK);
    let wav_bytes = unsafe { bytes_to_vec(&wav) };
    assert_eq!(&wav_bytes[..4], b"RIFF");
    assert_eq!(&wav_bytes[8..12], b"WAVE");
    unsafe { bof3_free_bytes(&mut wav) };

    let sep = tiny_sep();
    let mut midi = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_sep_decode_midi(sep.as_ptr(), sep.len(), 0, &mut midi) }, BOF3_OK);
    assert_eq!(&unsafe { bytes_to_vec(&midi) }[..4], b"MThd");
    unsafe { bof3_free_bytes(&mut midi) };

    // Message table JSON.
    let msg = synthetic_message_table();
    let mut msg_json = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_message_decode_json(msg.as_ptr(), msg.len(), &mut msg_json) }, BOF3_OK);
    let msg_text = String::from_utf8(unsafe { bytes_to_vec(&msg_json) }).unwrap();
    assert!(msg_text.contains("Hello{END}") && msg_text.contains("Ryu{END}"));
    unsafe { bof3_free_bytes(&mut msg_json) };

    // Generic asset codec list + export/import round-trip.
    let mut codecs_json = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_asset_codec_list_json(&mut codecs_json) }, BOF3_OK);
    let codecs_val: serde_json::Value = serde_json::from_slice(&unsafe { bytes_to_vec(&codecs_json) }).unwrap();
    assert!(codecs_val.as_array().unwrap().len() >= 10);
    unsafe { bof3_free_bytes(&mut codecs_json) };

    let palette_type = CString::new("palette").unwrap();
    let import_job =
        Bof3CodecJob { name: ptr::null(), input: clut_json.data, input_len: clut_json.len, companion: ptr::null(), companion_len: 0, has_index: 0, index: 0, has_load_arg: 0, load_arg: 0 };
    let mut reimported_clut = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_asset_codec_run(palette_type.as_ptr(), BOF3_CODEC_IMPORT, &import_job, &mut reimported_clut) }, BOF3_OK);
    assert_eq!(unsafe { bytes_to_vec(&reimported_clut) }, clut);
    unsafe {
        bof3_free_bytes(&mut reimported_clut);
        bof3_free_bytes(&mut clut_json);
    }

    // Unsupported direction returns BOF3_ERR_UNSUPPORTED.
    let seq_type = CString::new("sequence").unwrap();
    let mut ignored = Bof3Bytes::empty();
    let dummy_job = Bof3CodecJob { name: ptr::null(), input: sep.as_ptr(), input_len: sep.len(), companion: ptr::null(), companion_len: 0, has_index: 0, index: 0, has_load_arg: 0, load_arg: 0 };
    assert_eq!(unsafe { bof3_asset_codec_run(seq_type.as_ptr(), BOF3_CODEC_IMPORT, &dummy_job, &mut ignored) }, BOF3_ERR_UNSUPPORTED);

    // Derived outputs list on CLUT block yields JSON + PNG strip.
    let mut derived: *mut Bof3DerivedList = ptr::null_mut();
    assert_eq!(unsafe { bof3_asset_derive(BOF3_FORMAT_CLUT_BLOCK, CLUT_LOAD_ARG, clut.as_ptr(), clut.len(), &mut derived) }, BOF3_OK);
    let mut derived_count = 0usize;
    assert_eq!(unsafe { bof3_derived_list_count(derived, &mut derived_count) }, BOF3_OK);
    assert_eq!(derived_count, 2);
    let mut item0 = Bof3DerivedItem { role: ptr::null(), extension: ptr::null(), data: ptr::null(), len: 0 };
    assert_eq!(unsafe { bof3_derived_list_get(derived, 0, &mut item0) }, BOF3_OK);
    assert_eq!(unsafe { cstr_to_string(item0.role) }, "json");
    assert_eq!(unsafe { cstr_to_string(item0.extension) }, "json");
    assert!(item0.len > 0);
    let mut item1 = Bof3DerivedItem { role: ptr::null(), extension: ptr::null(), data: ptr::null(), len: 0 };
    assert_eq!(unsafe { bof3_derived_list_get(derived, 1, &mut item1) }, BOF3_OK);
    assert_eq!(unsafe { cstr_to_string(item1.role) }, "png");
    assert_eq!(unsafe { slice::from_raw_parts(item1.data, 8) }, b"\x89PNG\r\n\x1a\n");
    unsafe { bof3_derived_list_free(derived) };
}

#[test]
fn disc_reader_and_catalog_end_to_end() {
    let dir = out_dir("ffi_rust_disc_and_catalog");
    let src_dir = dir.join("files");
    fs::create_dir_all(&src_dir).unwrap();
    let emi_bytes = synthetic_emi_archive();
    fs::write(src_dir.join("AREA001.EMI"), &emi_bytes).unwrap();
    fs::write(src_dir.join("README.TXT"), b"synthetic disc").unwrap();

    let iso_path = dir.join("synthetic.iso");
    psx_cd::rebuild::iso_with_labels(&src_dir, &iso_path, psx_cd::rebuild::VolumeLabels { system: "BOF3-DISK", volume: "BOF3 FFI TEST" }).unwrap();

    let iso_cstr = CString::new(iso_path.to_str().unwrap()).unwrap();
    let mut disc: *mut Bof3Disc = ptr::null_mut();
    assert_eq!(unsafe { bof3_disc_open(iso_cstr.as_ptr(), &mut disc) }, BOF3_OK);
    assert!(!disc.is_null());

    let mut file_count = 0usize;
    assert_eq!(unsafe { bof3_disc_file_count(disc, &mut file_count) }, BOF3_OK);
    assert!(file_count >= 2);

    let mut found_emi = None;
    for idx in 0..file_count {
        let mut info = Bof3DiscFileInfo { path: ptr::null(), lba: 0, size: 0, is_directory: 0, is_xa: 0 };
        assert_eq!(unsafe { bof3_disc_file_info(disc, idx, &mut info) }, BOF3_OK);
        let path = unsafe { cstr_to_string(info.path) };
        if path.eq_ignore_ascii_case("AREA001.EMI") {
            assert_eq!(info.is_directory, 0);
            assert_eq!(info.size as usize, emi_bytes.len());
            found_emi = Some(idx);
        }
    }
    let emi_idx = found_emi.expect("AREA001.EMI in synthetic ISO");

    let mut read_at = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_disc_read_file_at(disc, emi_idx, &mut read_at) }, BOF3_OK);
    assert_eq!(unsafe { bytes_to_vec(&read_at) }, emi_bytes);
    unsafe { bof3_free_bytes(&mut read_at) };

    let emi_name = CString::new("area001.emi").unwrap();
    let mut read_by_name = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_disc_read_file(disc, emi_name.as_ptr(), &mut read_by_name) }, BOF3_OK);
    assert_eq!(unsafe { bytes_to_vec(&read_by_name) }, emi_bytes);
    unsafe { bof3_free_bytes(&mut read_by_name) };

    let missing_name = CString::new("DOES_NOT_EXIST.EMI").unwrap();
    let mut missing_buf = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_disc_read_file(disc, missing_name.as_ptr(), &mut missing_buf) }, BOF3_ERR_NOT_FOUND);

    // Catalog built directly from disc.
    let mut catalog: *mut Bof3Catalog = ptr::null_mut();
    assert_eq!(unsafe { bof3_catalog_from_disc(disc, &mut catalog) }, BOF3_OK);
    let mut cat_entries = 0usize;
    assert_eq!(unsafe { bof3_catalog_entry_count(catalog, &mut cat_entries) }, BOF3_OK);
    assert_eq!(cat_entries, 7);

    let mut cat_json = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_catalog_to_json(catalog, &mut cat_json) }, BOF3_OK);
    let cat_val: serde_json::Value = serde_json::from_slice(&unsafe { bytes_to_vec(&cat_json) }).unwrap();
    assert_eq!(cat_val["entries"], 7);
    assert!(!cat_val["groups"].as_array().unwrap().is_empty());

    // Manual catalog builder scanning a WORLD02/AREA105.EMI path.
    let mut builder: *mut Bof3CatalogBuilder = ptr::null_mut();
    assert_eq!(unsafe { bof3_catalog_builder_new(&mut builder) }, BOF3_OK);
    let area_path = CString::new("WORLD02/AREA105.EMI").unwrap();
    assert_eq!(unsafe { bof3_catalog_builder_scan_archive(builder, area_path.as_ptr(), emi_bytes.as_ptr(), emi_bytes.len()) }, BOF3_OK);
    let mut built_cat: *mut Bof3Catalog = ptr::null_mut();
    assert_eq!(unsafe { bof3_catalog_builder_build(builder, &mut built_cat) }, BOF3_OK);
    let mut built_json = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_catalog_to_json(built_cat, &mut built_json) }, BOF3_OK);
    let built_text = String::from_utf8(unsafe { bytes_to_vec(&built_json) }).unwrap();
    assert!(built_text.contains("Area 105 (WORLD02)"));

    unsafe {
        bof3_free_bytes(&mut built_json);
        bof3_catalog_free(built_cat);
        bof3_catalog_builder_free(builder);
        bof3_free_bytes(&mut cat_json);
        bof3_catalog_free(catalog);
        bof3_disc_close(disc);
    }
}

#[test]
fn error_paths_and_thread_local_error_isolation() {
    let dir = out_dir("ffi_rust_error_paths");

    // Invalid UTF-8 in C string path.
    let bad_utf8: [u8; 3] = [0xFF, 0xFE, 0x00];
    let mut disc: *mut Bof3Disc = ptr::null_mut();
    assert_eq!(unsafe { bof3_disc_open(bad_utf8.as_ptr().cast::<c_char>(), &mut disc) }, BOF3_ERR_INVALID_UTF8);
    assert!(disc.is_null());

    // Missing disc & EMI files return BOF3_ERR_IO.
    let missing = CString::new(dir.join("missing.iso").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { bof3_disc_open(missing.as_ptr(), &mut disc) }, BOF3_ERR_IO);
    let mut emi: *mut Bof3Emi = ptr::null_mut();
    assert_eq!(unsafe { bof3_emi_open_file(missing.as_ptr(), &mut emi) }, BOF3_ERR_IO);

    // Pack validation errors.
    let mut packed = Bof3Bytes::empty();
    assert_eq!(unsafe { bof3_emi_pack(0, ptr::null(), 0, &mut packed) }, BOF3_ERR_INVALID_ARGUMENT);
    assert_eq!(unsafe { bof3_emi_pack(0, ptr::null(), 1, &mut packed) }, BOF3_ERR_NULL_POINTER);

    // Decoder parse errors on truncated payloads.
    let short = [0u8; 4];
    let mut out = Bof3Bytes::empty();
    let mut out2 = Bof3Bytes::empty();
    let mut was_lz77 = 1u8;
    assert_eq!(unsafe { bof3_game_tables_decode_json(short.as_ptr(), short.len(), &mut out) }, BOF3_ERR_PARSE);
    assert_eq!(unsafe { bof3_encounter_decode_json(short.as_ptr(), short.len(), &mut out) }, BOF3_ERR_PARSE);
    assert_eq!(unsafe { bof3_sprite_unpack(short.as_ptr(), short.len(), &mut out, &mut was_lz77) }, BOF3_ERR_PARSE);
    assert_eq!(was_lz77, 0);
    assert_eq!(unsafe { bof3_sprite_export_palettes_json(short.as_ptr(), short.len(), &mut out) }, BOF3_ERR_PARSE);
    assert_eq!(unsafe { bof3_sprite_export_sheet(short.as_ptr(), short.len(), ptr::null(), 0, 0, 0, ptr::null(), &mut out, &mut out2) }, BOF3_ERR_INVALID_ARGUMENT);

    // Thread-local error isolation: another thread sees no error while this thread keeps its own.
    assert!(!bof3_last_error_message().is_null());
    std::thread::spawn(|| {
        assert!(bof3_last_error_message().is_null());
    })
    .join()
    .unwrap();
    assert!(!bof3_last_error_message().is_null());
    bof3_clear_last_error();
    assert!(bof3_last_error_message().is_null());
}
