// SPDX-License-Identifier: MIT
//! Differential verification subcommand backed by the live C++23 `openbof_ffi` library.

use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};

use bof3_emi::emi::{
    Archive as EmiArchive, HEADER_SIZE as EMI_HEADER_SIZE, MAGIC as EMI_MAGIC,
    SECTOR_SIZE as EMI_SECTOR_SIZE, TOC_ENTRY_SIZE as EMI_TOC_ENTRY_SIZE,
};
use bof3_openbof_ffi::{
    ABI_VERSION, MEMCARD_SLOT_COUNT, abi_version, emi_entry_info, emi_extract_entry, emi_inspect,
    memcard_read_slot, memcard_validate, tim_decode_rgba8, tim_inspect, vab_decode_sample_pcm16,
    vab_inspect, vab_sample_info,
};
use clap::Subcommand;
use psx_formats::adpcm::{
    BLOCK_BYTES as ADPCM_BLOCK_BYTES, BLOCK_SAMPLES as ADPCM_BLOCK_SAMPLES, State as AdpcmState,
    decode_block as adpcm_decode_block,
};
use psx_formats::gfx::clut::word_to_view;
use psx_formats::gfx::tim::{File as TimFile, Mode as TimMode};
use psx_formats::vab::Bank as VabBank;

/// Exit codes: 0 match/valid, 1 mismatch/invalid, 2 I/O or parse error.
const EXIT_OK: i32 = 0;
const EXIT_DIFFERS: i32 = 1;

/// Verify files against the live C++23 `openbof_ffi` shared library.
#[derive(Subcommand)]
pub(crate) enum Command {
    /// Validate a PlayStation memory card image via `openbof_ffi`.
    Memcard {
        /// The 128 KiB memory card image (`.mcr`).
        card: PathBuf,
    },
    /// Compare Rust `emi::Archive` parsing against `openbof_ffi`.
    Emi {
        /// The EMI archive file (`.emi`).
        file: PathBuf,
    },
    /// Compare Rust `psx_formats::gfx::tim` parsing against `openbof_ffi`.
    Tim {
        /// The TIM image file (`.tim`).
        file: PathBuf,
    },
    /// Compare Rust `psx_formats::vab::Bank` parsing against `openbof_ffi`.
    Vab {
        /// The VAB header file (`.vh`).
        vh: PathBuf,
        /// The VAB body file (`.vb`).
        vb: PathBuf,
    },
}

pub(crate) fn run(command: Command) -> Result<i32, String> {
    match command {
        Command::Memcard { card } => verify_memcard(&card),
        Command::Emi { file } => verify_emi(&file),
        Command::Tim { file } => verify_tim(&file),
        Command::Vab { vh, vb } => verify_vab(&vh, &vb),
    }
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn check_eq<T: PartialEq + Display>(mismatches: &mut Vec<String>, field: &str, rs: T, cpp: T) {
    if rs != cpp {
        mismatches.push(format!("{field}: rust={rs} cpp={cpp}"));
    }
}

fn finish_check(mismatches: &[String]) -> i32 {
    if mismatches.is_empty() {
        println!("status: ok");
        EXIT_OK
    } else {
        println!("status: mismatch");
        for mismatch in mismatches {
            eprintln!("mismatch: {mismatch}");
        }
        EXIT_DIFFERS
    }
}

fn verify_abi(abi: u32, mismatches: &mut Vec<String>) {
    check_eq(mismatches, "abi_version", ABI_VERSION, abi);
}

fn verify_memcard(path: &Path) -> Result<i32, String> {
    let card = read_bytes(path)?;
    let abi = abi_version();
    let valid = memcard_validate(&card)
        .map_err(|status| format!("{}: openbof_memcard_validate failed: {status:?}", path.display()))?;

    println!("memcard: {}", path.display());
    println!("abi_version: {abi}");
    println!("valid: {valid}");

    if abi != ABI_VERSION {
        eprintln!("mismatch: abi_version: expected={ABI_VERSION} got={abi}");
        return Ok(EXIT_DIFFERS);
    }
    if !valid {
        return Ok(EXIT_DIFFERS);
    }

    let mut occupied = Vec::new();
    for slot in 1..=MEMCARD_SLOT_COUNT {
        let info = memcard_read_slot(&card, slot, None).map_err(|status| {
            format!(
                "{}: openbof_memcard_read_slot({slot}) failed: {status:?}",
                path.display()
            )
        })?;
        if info.occupied != 0 {
            occupied.push((slot, info));
        }
    }

    println!("occupied_slots: {}", occupied.len());
    for (slot, info) in occupied {
        println!(
            "  slot {slot}: {} (state=0x{:08x}, size={}, next={})",
            info.filename_str(),
            info.state,
            info.size,
            info.next_block
        );
    }
    Ok(EXIT_OK)
}

fn verify_emi(path: &Path) -> Result<i32, String> {
    let bytes = read_bytes(path)?;
    let abi = abi_version();
    let emi_rs = EmiArchive::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let emi_cpp = emi_inspect(&bytes)
        .map_err(|status| format!("{}: openbof_emi_inspect failed: {status:?}", path.display()))?;

    let mut mismatches = Vec::new();
    verify_abi(abi, &mut mismatches);
    check_eq(&mut mismatches, "version", emi_rs.version(), emi_cpp.version);
    check_eq(
        &mut mismatches,
        "entry_count",
        emi_rs.entries().len(),
        emi_cpp.entry_count as usize,
    );
    check_eq(
        &mut mismatches,
        "sector_size",
        EMI_SECTOR_SIZE,
        u64::from(emi_cpp.sector_size),
    );
    let rs_magic = core::str::from_utf8(EMI_MAGIC)
        .map_err(|e| format!("invalid EMI_MAGIC constant: {e}"))?;
    check_eq(&mut mismatches, "magic", rs_magic, &emi_cpp.magic_str());

    let shared_count = emi_rs.entries().len().min(emi_cpp.entry_count as usize);
    for (idx, e_rs) in emi_rs.entries().iter().take(shared_count).enumerate() {
        let index_u32 = u32::try_from(idx).map_err(|_| format!("entry index overflows u32: {idx}"))?;
        let e_cpp = emi_entry_info(&bytes, index_u32).map_err(|status| {
            format!(
                "{}: openbof_emi_entry_info({idx}) failed: {status:?}",
                path.display()
            )
        })?;
        check_eq(&mut mismatches, &format!("entry[{idx}].offset"), e_rs.offset, e_cpp.offset);
        check_eq(&mut mismatches, &format!("entry[{idx}].size"), e_rs.size, e_cpp.size);
        check_eq(&mut mismatches, &format!("entry[{idx}].ram_ptr"), e_rs.ram_ptr, e_cpp.ram_ptr);
        check_eq(
            &mut mismatches,
            &format!("entry[{idx}].first_word"),
            e_rs.first4,
            e_cpp.first_word,
        );
        check_eq(
            &mut mismatches,
            &format!("entry[{idx}].file_type"),
            e_rs.file_type,
            e_cpp.file_type,
        );

        let toc_at = (EMI_HEADER_SIZE + u64::from(index_u32) * EMI_TOC_ENTRY_SIZE) as usize;
        if let Some(raw) = bytes.get(toc_at + 14..toc_at + 16) {
            let raw_unknown = u16::from_le_bytes([raw[0], raw[1]]);
            check_eq(
                &mut mismatches,
                &format!("entry[{idx}].table_unknown"),
                raw_unknown,
                e_cpp.table_unknown,
            );
        }

        let payload_rs = emi_rs
            .payload(&bytes, idx)
            .map_err(|e| format!("{}: entry {idx} payload: {e}", path.display()))?;
        check_eq(
            &mut mismatches,
            &format!("entry[{idx}].payload_len"),
            payload_rs.len(),
            e_cpp.size as usize,
        );
        let payload_cpp = emi_extract_entry(&bytes, index_u32).map_err(|status| {
            format!(
                "{}: openbof_emi_extract_entry({idx}) failed: {status:?}",
                path.display()
            )
        })?;
        check_eq(
            &mut mismatches,
            &format!("entry[{idx}].payload_cpp_len"),
            payload_rs.len(),
            payload_cpp.len(),
        );
        if payload_rs != payload_cpp.as_slice() {
            let first_diff = payload_rs
                .iter()
                .zip(payload_cpp.iter())
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| payload_rs.len().min(payload_cpp.len()));
            mismatches.push(format!("entry[{idx}].payload_bytes: differs at offset {first_diff}"));
        }
    }

    println!("emi: {}", path.display());
    println!("abi_version: {abi}");
    println!("magic: {}", emi_cpp.magic_str());
    println!("version: {}", emi_cpp.version);
    println!("sector_size: {}", emi_cpp.sector_size);
    println!("entry_count: {}", emi_cpp.entry_count);
    Ok(finish_check(&mismatches))
}

fn verify_tim(path: &Path) -> Result<i32, String> {
    let bytes = read_bytes(path)?;
    let abi = abi_version();
    let tim_rs = TimFile::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let tim_cpp = tim_inspect(&bytes)
        .map_err(|status| format!("{}: openbof_tim_inspect failed: {status:?}", path.display()))?;

    let mut mismatches = Vec::new();
    verify_abi(abi, &mut mismatches);
    check_eq(&mut mismatches, "mode", tim_rs.mode.value(), tim_cpp.mode);

    let rs_has_clut = u8::from(tim_rs.clut.is_some());
    let rs_flags = tim_rs.mode.value() | (u32::from(tim_rs.clut.is_some()) << 3);
    check_eq(&mut mismatches, "flags", rs_flags, tim_cpp.flags);
    check_eq(&mut mismatches, "has_clut", rs_has_clut, tim_cpp.has_clut);

    if let Some(clut_rs) = &tim_rs.clut
        && tim_cpp.has_clut != 0
    {
        check_eq(&mut mismatches, "clut_x", clut_rs.x, tim_cpp.clut_x);
        check_eq(&mut mismatches, "clut_y", clut_rs.y, tim_cpp.clut_y);
        check_eq(
            &mut mismatches,
            "clut_width_words",
            clut_rs.width,
            tim_cpp.clut_width_words,
        );
        check_eq(
            &mut mismatches,
            "clut_height",
            clut_rs.height,
            tim_cpp.clut_height,
        );
    }

    check_eq(&mut mismatches, "image_x", tim_rs.image.x, tim_cpp.image_x);
    check_eq(&mut mismatches, "image_y", tim_rs.image.y, tim_cpp.image_y);
    check_eq(
        &mut mismatches,
        "image_width_words",
        tim_rs.image.width,
        tim_cpp.image_width_words,
    );
    check_eq(
        &mut mismatches,
        "image_height",
        tim_rs.image.height,
        tim_cpp.image_height,
    );

    let rs_pixel_width = match tim_rs.mode {
        TimMode::Four => u32::from(tim_rs.image.width) * 4,
        TimMode::Eight => u32::from(tim_rs.image.width) * 2,
        TimMode::Fifteen => u32::from(tim_rs.image.width),
    };
    check_eq(&mut mismatches, "pixel_width", rs_pixel_width, tim_cpp.pixel_width);
    check_eq(
        &mut mismatches,
        "pixel_height",
        u32::from(tim_rs.image.height),
        tim_cpp.pixel_height,
    );

    let (cpp_w, cpp_h, cpp_rgba) = tim_decode_rgba8(&bytes, 0).map_err(|status| {
        format!("{}: openbof_tim_decode_rgba8 failed: {status:?}", path.display())
    })?;
    let (rs_w, rs_h, rs_rgba) = decode_tim_rgba8_rust(&tim_rs, 0);
    check_eq(&mut mismatches, "decoded_width", rs_w, cpp_w);
    check_eq(&mut mismatches, "decoded_height", rs_h, cpp_h);
    if rs_rgba != cpp_rgba {
        let first_diff = rs_rgba
            .iter()
            .zip(cpp_rgba.iter())
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| rs_rgba.len().min(cpp_rgba.len()));
        mismatches.push(format!("decoded_rgba8: differs at byte {first_diff}"));
    }

    println!("tim: {}", path.display());
    println!("abi_version: {abi}");
    println!("mode: {}", tim_cpp.mode);
    println!("has_clut: {}", tim_cpp.has_clut != 0);
    println!("pixels: {}x{}", tim_cpp.pixel_width, tim_cpp.pixel_height);
    println!("rgba_bytes: {}", cpp_rgba.len());
    Ok(finish_check(&mismatches))
}

fn decode_tim_rgba8_rust(tim: &TimFile, clut_row: usize) -> (u32, u32, Vec<u8>) {
    let height = u32::from(tim.image.height);
    let (width, rgba) = match tim.mode {
        TimMode::Four | TimMode::Eight => {
            let bits = if tim.mode == TimMode::Four { 4 } else { 8 };
            let pixels_per_word = 16 / bits;
            let mask = (1u16 << bits) - 1;
            let clut = tim.clut.as_ref().expect("indexed TIM has CLUT");
            let row_start = clut_row * usize::from(clut.width);
            let width = u32::from(tim.image.width) * pixels_per_word as u32;
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            for &word in &tim.image.words {
                for lane in 0..pixels_per_word {
                    let idx = usize::from((word >> (lane * bits)) & mask);
                    out.extend_from_slice(&word_to_view(clut.words[row_start + idx]));
                }
            }
            (width, out)
        }
        TimMode::Fifteen => {
            let width = u32::from(tim.image.width);
            let mut out = Vec::with_capacity((width * height * 4) as usize);
            for &word in &tim.image.words {
                out.extend_from_slice(&word_to_view(word));
            }
            (width, out)
        }
    };
    (width, height, rgba)
}

fn decode_vab_sample_pcm16_rust(vb: &[u8], offset: u64, size: u32) -> Vec<i16> {
    let start = offset as usize;
    let end = start + size as usize;
    let blocks = vb[start..end].len() / ADPCM_BLOCK_BYTES;
    let mut state = AdpcmState::default();
    let mut pcm = Vec::with_capacity(blocks * ADPCM_BLOCK_SAMPLES);
    for b in 0..blocks {
        let block_at = start + b * ADPCM_BLOCK_BYTES;
        let block: &[u8; ADPCM_BLOCK_BYTES] = vb[block_at..block_at + ADPCM_BLOCK_BYTES]
            .try_into()
            .expect("16-byte ADPCM block");
        let mut out = [0i16; ADPCM_BLOCK_SAMPLES];
        adpcm_decode_block(block, &mut out, &mut state);
        pcm.extend_from_slice(&out);
    }
    pcm
}

fn verify_vab(vh_path: &Path, vb_path: &Path) -> Result<i32, String> {
    let vh_bytes = read_bytes(vh_path)?;
    let vb_bytes = read_bytes(vb_path)?;
    let abi = abi_version();
    let bank_rs = VabBank::parse(&vh_bytes, &vb_bytes)
        .map_err(|e| format!("{}, {}: {e}", vh_path.display(), vb_path.display()))?;
    let vab_cpp = vab_inspect(&vh_bytes, &vb_bytes).map_err(|status| {
        format!(
            "{}, {}: openbof_vab_inspect failed: {status:?}",
            vh_path.display(),
            vb_path.display()
        )
    })?;

    let mut mismatches = Vec::new();
    verify_abi(abi, &mut mismatches);
    check_eq(&mut mismatches, "version", bank_rs.version, vab_cpp.version);
    check_eq(&mut mismatches, "id", bank_rs.id, vab_cpp.id);
    check_eq(&mut mismatches, "bank_bytes", bank_rs.file_size, vab_cpp.bank_bytes);
    check_eq(
        &mut mismatches,
        "header_bytes",
        bank_rs.header_size() as u32,
        vab_cpp.header_bytes,
    );
    check_eq(
        &mut mismatches,
        "body_bytes",
        bank_rs.body_len() as u32,
        vab_cpp.body_bytes,
    );
    check_eq(
        &mut mismatches,
        "program_blocks",
        u32::from(bank_rs.program_count),
        vab_cpp.program_blocks,
    );
    check_eq(
        &mut mismatches,
        "declared_tones",
        u32::from(bank_rs.declared_tones),
        vab_cpp.tone_count,
    );
    check_eq(
        &mut mismatches,
        "tone_count",
        u32::from(bank_rs.tone_count),
        vab_cpp.tone_count,
    );
    check_eq(
        &mut mismatches,
        "sample_count",
        u32::from(bank_rs.vag_count),
        vab_cpp.sample_count,
    );

    let rs_adpcm_frames: u32 = bank_rs
        .vags
        .iter()
        .map(|vag| vag.size / ADPCM_BLOCK_BYTES as u32)
        .sum();
    check_eq(
        &mut mismatches,
        "adpcm_frames",
        rs_adpcm_frames,
        vab_cpp.adpcm_frames,
    );

    let shared_samples = u32::from(bank_rs.vag_count).min(vab_cpp.sample_count);
    let mut total_pcm_samples = 0usize;
    for sample_index in 1..=shared_samples {
        let vag = &bank_rs.vags[sample_index as usize];
        let (cpp_offset, cpp_size) = vab_sample_info(&vh_bytes, &vb_bytes, sample_index)
            .map_err(|status| {
                format!(
                    "{}, {}: openbof_vab_sample_info({sample_index}) failed: {status:?}",
                    vh_path.display(),
                    vb_path.display()
                )
            })?;
        check_eq(
            &mut mismatches,
            &format!("sample[{sample_index}].offset"),
            u64::from(vag.offset),
            cpp_offset,
        );
        check_eq(
            &mut mismatches,
            &format!("sample[{sample_index}].size"),
            vag.size,
            cpp_size,
        );

        let cpp_pcm = vab_decode_sample_pcm16(&vh_bytes, &vb_bytes, sample_index).map_err(
            |status| {
                format!(
                    "{}, {}: openbof_vab_decode_sample_pcm16({sample_index}) failed: {status:?}",
                    vh_path.display(),
                    vb_path.display()
                )
            },
        )?;
        let rs_pcm = decode_vab_sample_pcm16_rust(&vb_bytes, u64::from(vag.offset), vag.size);
        total_pcm_samples += cpp_pcm.len();
        check_eq(
            &mut mismatches,
            &format!("sample[{sample_index}].pcm_len"),
            rs_pcm.len(),
            cpp_pcm.len(),
        );
        if rs_pcm != cpp_pcm {
            let first_diff = rs_pcm
                .iter()
                .zip(cpp_pcm.iter())
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| rs_pcm.len().min(cpp_pcm.len()));
            mismatches.push(format!(
                "sample[{sample_index}].pcm16: differs at sample {first_diff}"
            ));
        }
    }

    println!("vab: {} + {}", vh_path.display(), vb_path.display());
    println!("abi_version: {abi}");
    println!("version: {}", vab_cpp.version);
    println!("programs: {}", vab_cpp.program_blocks);
    println!("tones: {}", vab_cpp.tone_count);
    println!("samples: {}", vab_cpp.sample_count);
    println!("adpcm_frames: {}", vab_cpp.adpcm_frames);
    println!("pcm_samples: {total_pcm_samples}");
    Ok(finish_check(&mismatches))
}
