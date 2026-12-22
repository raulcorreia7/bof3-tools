#![cfg(feature = "live-ffi")]

use std::path::PathBuf;

use bof3_formats::save;
use bof3_openbof_ffi::{
    ABI_VERSION, MEMCARD_BLOCK_SIZE, MEMCARD_FRAME_SIZE, MEMCARD_SIZE, MEMCARD_SLOT_COUNT, TimMode,
    abi_version, emi_entry_info, emi_inspect, memcard_format_blank, memcard_frame_checksum,
    memcard_read_slot, memcard_validate, memcard_write_slot, tim_inspect, vab_inspect,
};
use emi::{Archive as EmiArchive, HEADER_SIZE as EMI_HEADER_SIZE, MAGIC as EMI_MAGIC, SECTOR_SIZE as EMI_SECTOR_SIZE, TOC_ENTRY_SIZE as EMI_TOC_ENTRY_SIZE};
use psx_formats::adpcm::BLOCK_BYTES as ADPCM_BLOCK_BYTES;
use psx_formats::gfx::tim::{File as TimFile, Mode as PsxTimMode};
use psx_formats::vab::Bank as VabBank;

fn golden_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("BOF3_GOLDEN_DIR")?;
    if dir.is_empty() {
        return None;
    }
    Some(PathBuf::from(dir))
}

fn ps1_frame_xor(frame: &[u8]) -> u8 {
    frame[..MEMCARD_FRAME_SIZE - 1]
        .iter()
        .fold(0u8, |acc, &byte| acc ^ byte)
}

fn assert_memcard_directory_parity(card: &[u8], label: &str) {
    assert_eq!(card.len(), MEMCARD_SIZE, "{label}: card size");
    assert_eq!(card.len(), save::CARD_BYTES, "{label}: save::CARD_BYTES parity");
    assert!(memcard_validate(card).expect("validate card"), "{label}: C++23 validate");

    // Verify header frame (0), directory frames (1..=15), broken-sector list (16..=35),
    // and test sector mirror (63) XOR checksums match both C++23 and the raw frame trailer byte.
    let checked_frames = (0..=35u32).chain(core::iter::once(63u32));
    for frame_idx in checked_frames {
        let start = frame_idx as usize * MEMCARD_FRAME_SIZE;
        let frame = &card[start..start + MEMCARD_FRAME_SIZE];
        let cpp_sum = memcard_frame_checksum(frame).expect("frame checksum");
        let rust_sum = ps1_frame_xor(frame);
        assert_eq!(cpp_sum, rust_sum, "{label}: frame {frame_idx} XOR checksum C++23 vs Rust");
        assert_eq!(
            cpp_sum,
            frame[MEMCARD_FRAME_SIZE - 1],
            "{label}: frame {frame_idx} checksum matches trailer byte"
        );
    }

    // Verify every directory slot metadata field returned by C++23 matches the raw PS1 directory frame.
    for slot in 1..=MEMCARD_SLOT_COUNT {
        let start = slot as usize * MEMCARD_FRAME_SIZE;
        let frame = &card[start..start + MEMCARD_FRAME_SIZE];
        let raw_state = u32::from_le_bytes(frame[0..4].try_into().expect("state"));
        let raw_size = u32::from_le_bytes(frame[4..8].try_into().expect("size"));
        let raw_next = u16::from_le_bytes(frame[8..10].try_into().expect("next_block"));
        let raw_name_slice = &frame[0x0A..0x0A + 20];
        let raw_name_len = raw_name_slice
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(raw_name_slice.len());
        let raw_name = String::from_utf8_lossy(&raw_name_slice[..raw_name_len]).into_owned();
        let raw_occupied = u8::from(raw_state != 0xA0 && raw_state != 0xFF && raw_state != u32::MAX);

        let info = memcard_read_slot(card, slot, None).expect("read slot");
        assert_eq!(info.state, raw_state, "{label}: slot {slot} state");
        assert_eq!(info.size, raw_size, "{label}: slot {slot} size");
        assert_eq!(info.next_block, raw_next, "{label}: slot {slot} next_block");
        assert_eq!(info.occupied, raw_occupied, "{label}: slot {slot} occupied");
        assert_eq!(info.filename_str(), raw_name, "{label}: slot {slot} filename");
    }
}

#[test]
fn abi_and_memcard_round_trip() {
    assert_eq!(abi_version(), ABI_VERSION);
    assert_eq!(save::CARD_BYTES, MEMCARD_SIZE);
    assert_eq!(save::BLOCK_BYTES, MEMCARD_BLOCK_SIZE);

    let mut card = vec![0xAAu8; MEMCARD_SIZE];
    memcard_format_blank(&mut card).expect("format blank");
    assert!(memcard_validate(&card).expect("validate blank"));

    let sum = memcard_frame_checksum(&card[..MEMCARD_FRAME_SIZE]).expect("checksum");
    assert_eq!(sum, card[MEMCARD_FRAME_SIZE - 1]);

    let mut payload = vec![0u8; MEMCARD_BLOCK_SIZE];
    payload[0] = b'S';
    payload[1] = b'C';
    payload[2] = 0x11;
    payload[3] = 1;
    memcard_write_slot(&mut card, 1, "BASLUS-00422TEST", Some(&payload)).expect("write slot");
    assert!(memcard_validate(&card).expect("validate after write"));

    let mut read_back = vec![0u8; MEMCARD_BLOCK_SIZE];
    let info = memcard_read_slot(&card, 1, Some(&mut read_back)).expect("read slot");
    assert_eq!(info.occupied, 1);
    assert_eq!(info.filename_str(), "BASLUS-00422TEST");
    assert_eq!(read_back, payload);

    // Cross-check C++23 memory card writer against `bof3_formats::save` using a BoF3 save filename
    // and valid SaveData 16-bit byte sum.
    let bof3_name = "BASLUS-00422BOF301";
    let mut bof3_block = vec![0u8; MEMCARD_BLOCK_SIZE];
    bof3_block[0..4].copy_from_slice(&[b'S', b'C', 0x11, 1]);
    let save_data = &mut bof3_block[save::PAYLOAD_OFFSET..][..save::PAYLOAD_BYTES];
    save_data[0x00..0x04].copy_from_slice(b"BOF3");
    save_data[0xCA8] = 12; // summary level
    save_data[0xCB0..0xCB4].copy_from_slice(&1234u32.to_le_bytes()); // summary exp
    let cksum = save::checksum(save_data);
    save_data[0x70..0x72].copy_from_slice(&cksum.to_le_bytes());

    let mut bof3_card = vec![0u8; MEMCARD_SIZE];
    memcard_format_blank(&mut bof3_card).expect("format blank for bof3 save");
    memcard_write_slot(&mut bof3_card, 1, bof3_name, Some(&bof3_block)).expect("write bof3 save");
    assert_memcard_directory_parity(&bof3_card, "bof3_save_card");

    let rust_slots = save::slots(&bof3_card).expect("bof3_formats::save::slots");
    let cpp_slot = memcard_read_slot(&bof3_card, 1, None).expect("cpp read bof3 save slot");
    assert_eq!(rust_slots.len(), 1);
    assert_eq!(rust_slots[0].block, 1);
    assert_eq!(rust_slots[0].name, cpp_slot.filename_str());
    assert_eq!(cpp_slot.occupied, 1);
    assert_eq!(cpp_slot.size, MEMCARD_BLOCK_SIZE as u32);

    let mut cpp_block = vec![0u8; MEMCARD_BLOCK_SIZE];
    memcard_read_slot(&bof3_card, 1, Some(&mut cpp_block)).expect("cpp read bof3 save payload");
    assert_eq!(cpp_block, bof3_block);
    let rust_payload = save::payload(&bof3_card, rust_slots[0].block);
    assert_eq!(rust_payload, &cpp_block[save::PAYLOAD_OFFSET..][..save::PAYLOAD_BYTES]);
    assert_eq!(save::stored_checksum(rust_payload), save::checksum(rust_payload));
}

#[test]
fn golden_tim_parity() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping live golden TIM parity test");
        return;
    };

    let tim_bytes = std::fs::read(dir.join("synthetic.tim")).expect("read synthetic.tim");
    let tim_cpp = tim_inspect(&tim_bytes).expect("inspect tim via openbof_ffi");
    let tim_rs = TimFile::read(&tim_bytes).expect("read tim via psx_formats");

    assert_eq!(tim_rs.mode, PsxTimMode::Four);
    assert_eq!(tim_cpp.mode, TimMode::Indexed4 as u32);
    assert_eq!(tim_rs.mode.value(), tim_cpp.mode, "TIM mode");

    let raw_flags = u32::from_le_bytes(tim_bytes[4..8].try_into().expect("tim flags"));
    let rs_flags = tim_rs.mode.value() | (u32::from(tim_rs.clut.is_some()) << 3);
    assert_eq!(raw_flags, 0x08);
    assert_eq!(rs_flags, tim_cpp.flags, "TIM flags");
    assert_eq!(u8::from(tim_rs.clut.is_some()), tim_cpp.has_clut, "TIM has_clut");

    let clut_rs = tim_rs.clut.as_ref().expect("synthetic.tim has CLUT");
    assert_eq!(tim_cpp.has_clut, 1);
    assert_eq!(clut_rs.x, tim_cpp.clut_x, "TIM clut_x");
    assert_eq!(clut_rs.y, tim_cpp.clut_y, "TIM clut_y");
    assert_eq!(clut_rs.width, tim_cpp.clut_width_words, "TIM clut_width_words");
    assert_eq!(clut_rs.height, tim_cpp.clut_height, "TIM clut_height");

    assert_eq!(tim_rs.image.x, tim_cpp.image_x, "TIM image_x");
    assert_eq!(tim_rs.image.y, tim_cpp.image_y, "TIM image_y");
    assert_eq!(tim_rs.image.width, tim_cpp.image_width_words, "TIM image_width_words");
    assert_eq!(tim_rs.image.height, tim_cpp.image_height, "TIM image_height");

    let rs_pixel_width = match tim_rs.mode {
        PsxTimMode::Four => u32::from(tim_rs.image.width) * 4,
        PsxTimMode::Eight => u32::from(tim_rs.image.width) * 2,
        PsxTimMode::Fifteen => u32::from(tim_rs.image.width),
    };
    assert_eq!(rs_pixel_width, tim_cpp.pixel_width, "TIM pixel_width");
    assert_eq!(u32::from(tim_rs.image.height), tim_cpp.pixel_height, "TIM pixel_height");
    assert_eq!(tim_cpp.pixel_width, 16);
    assert_eq!(tim_cpp.pixel_height, 16);
    assert_eq!(tim_rs.write(), tim_bytes, "TIM round-trip must be byte-exact");
}

#[test]
fn golden_emi_parity() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping live golden EMI parity test");
        return;
    };

    let emi_bytes = std::fs::read(dir.join("synthetic.emi")).expect("read synthetic.emi");
    let emi_cpp = emi_inspect(&emi_bytes).expect("inspect emi via openbof_ffi");
    let emi_rs = EmiArchive::parse(&emi_bytes).expect("parse emi via emi crate");

    assert_eq!(emi_rs.version(), emi_cpp.version, "EMI version");
    assert_eq!(
        emi_rs.entries().len() as u32,
        emi_cpp.entry_count,
        "EMI entry_count"
    );
    assert_eq!(
        EMI_SECTOR_SIZE,
        u64::from(emi_cpp.sector_size),
        "EMI sector_size"
    );
    assert_eq!(
        core::str::from_utf8(EMI_MAGIC).expect("EMI_MAGIC utf-8"),
        emi_cpp.magic_str(),
        "EMI magic"
    );
    assert_eq!(emi_cpp.magic_str(), "MATH_TBL");
    assert_eq!(emi_cpp.entry_count, 2);
    assert_eq!(emi_cpp.sector_size, 0x800);

    for (idx, e_rs) in emi_rs.entries().iter().enumerate() {
        let e_cpp = emi_entry_info(&emi_bytes, idx as u32).expect("emi entry info via openbof_ffi");
        assert_eq!(e_rs.offset, e_cpp.offset, "EMI entry {idx} offset");
        assert_eq!(e_rs.size, e_cpp.size, "EMI entry {idx} size");
        assert_eq!(e_rs.ram_ptr, e_cpp.ram_ptr, "EMI entry {idx} ram_ptr");
        assert_eq!(e_rs.first4, e_cpp.first_word, "EMI entry {idx} first_word");
        assert_eq!(e_rs.file_type, e_cpp.file_type, "EMI entry {idx} file_type");

        // Rust `emi::Entry` does not store bytes 14..16 of the TOC record; verify `table_unknown`
        // directly against the raw TOC bytes.
        let toc_at = (EMI_HEADER_SIZE + idx as u64 * EMI_TOC_ENTRY_SIZE) as usize;
        let raw_table_unknown =
            u16::from_le_bytes(emi_bytes[toc_at + 14..toc_at + 16].try_into().expect("table_unknown"));
        assert_eq!(raw_table_unknown, e_cpp.table_unknown, "EMI entry {idx} table_unknown");

        let payload = emi_rs.payload(&emi_bytes, idx).expect("EMI payload slice");
        assert_eq!(payload.len(), e_cpp.size as usize, "EMI entry {idx} payload len");
    }
}

#[test]
fn golden_vab_parity() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping live golden VAB parity test");
        return;
    };

    let vh_bytes = std::fs::read(dir.join("synthetic.vh")).expect("read synthetic.vh");
    let vb_bytes = std::fs::read(dir.join("synthetic.vb")).expect("read synthetic.vb");
    let vab_cpp = vab_inspect(&vh_bytes, &vb_bytes).expect("inspect vab via openbof_ffi");
    let bank_rs = VabBank::parse(&vh_bytes, &vb_bytes).expect("parse vab via psx_formats");

    assert_eq!(bank_rs.problems(), [], "synthetic VAB has no format problems");
    assert_eq!(bank_rs.encode_header(), vh_bytes, "synthetic.vh round-trip must be byte-exact");

    assert_eq!(bank_rs.version, vab_cpp.version, "VAB version");
    assert_eq!(vab_cpp.version, 7);
    assert_eq!(bank_rs.id, vab_cpp.id, "VAB id");
    assert_eq!(bank_rs.file_size, vab_cpp.bank_bytes, "VAB bank_bytes / file_size");
    assert_eq!(
        bank_rs.header_size() as u32,
        vab_cpp.header_bytes,
        "VAB header_bytes"
    );
    assert_eq!(
        bank_rs.body_len() as u32,
        vab_cpp.body_bytes,
        "VAB body_bytes"
    );
    assert_eq!(
        u32::from(bank_rs.program_count),
        vab_cpp.program_blocks,
        "VAB program_blocks"
    );
    assert_eq!(
        u32::from(bank_rs.declared_tones),
        vab_cpp.tone_count,
        "VAB declared_tones vs tone_count"
    );
    assert_eq!(
        u32::from(bank_rs.tone_count),
        vab_cpp.tone_count,
        "VAB usable tone_count"
    );
    assert_eq!(
        u32::from(bank_rs.vag_count),
        vab_cpp.sample_count,
        "VAB sample_count / vag_count"
    );

    // Note: `openbof_ffi::VabInfo::adpcm_frames` counts 16-byte SPU ADPCM blocks across the bank body.
    let rs_adpcm_blocks: u32 = bank_rs
        .vags
        .iter()
        .map(|vag| vag.size / ADPCM_BLOCK_BYTES as u32)
        .sum();
    assert_eq!(rs_adpcm_blocks, vab_cpp.adpcm_frames, "VAB adpcm_frames (16-byte blocks)");
    assert_eq!(vab_cpp.adpcm_frames, 2);
}

#[test]
fn golden_memcard_parity() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping live golden memcard parity test");
        return;
    };

    let blank = std::fs::read(dir.join("memcard_blank.mcr")).expect("read memcard_blank.mcr");
    assert_memcard_directory_parity(&blank, "memcard_blank.mcr");

    let mut rebuilt_blank = vec![0u8; MEMCARD_SIZE];
    memcard_format_blank(&mut rebuilt_blank).expect("format blank");
    assert_eq!(rebuilt_blank, blank, "memcard_blank.mcr byte-for-byte rebuild");

    // `bof3_formats::save::slots` validates card size and "MC" header, and filters to BoF3's
    // `BASLUS-00422BOF3*` filename prefix.
    assert!(save::slots(&blank).expect("save::slots on blank").is_empty());

    let one_slot =
        std::fs::read(dir.join("memcard_one_slot.mcr")).expect("read memcard_one_slot.mcr");
    assert_memcard_directory_parity(&one_slot, "memcard_one_slot.mcr");

    let slot_info = memcard_read_slot(&one_slot, 1, None).expect("read golden slot 1");
    assert_eq!(slot_info.occupied, 1);
    assert_eq!(slot_info.filename_str(), "BASLUS-00422TEST");

    let mut rebuilt_one_slot = blank.clone();
    memcard_write_slot(&mut rebuilt_one_slot, 1, "BASLUS-00422TEST", None)
        .expect("write synthetic slot");
    assert_eq!(rebuilt_one_slot, one_slot, "memcard_one_slot.mcr byte-for-byte rebuild");

    // Synthetic fixture uses `BASLUS-00422TEST` rather than `BASLUS-00422BOF3*`, so
    // `bof3_formats::save::slots` accepts the card header and intentionally returns empty.
    assert!(
        save::slots(&one_slot)
            .expect("save::slots on one_slot")
            .is_empty()
    );
}
