#![cfg(feature = "live-ffi")]

use std::path::PathBuf;

use bof3_openbof_ffi::{
    ABI_VERSION, MEMCARD_BLOCK_SIZE, MEMCARD_FRAME_SIZE, MEMCARD_SIZE, TimMode, abi_version,
    emi_entry_info, emi_inspect, memcard_format_blank, memcard_frame_checksum, memcard_read_slot,
    memcard_validate, memcard_write_slot, tim_inspect, vab_inspect,
};

fn golden_dir() -> Option<PathBuf> {
    std::env::var_os("BOF3_GOLDEN_DIR").map(PathBuf::from)
}

#[test]
fn abi_and_memcard_round_trip() {
    assert_eq!(abi_version(), ABI_VERSION);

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
}

#[test]
fn golden_vectors_match_cpp23_and_rust() {
    let Some(dir) = golden_dir() else {
        eprintln!("BOF3_GOLDEN_DIR unset; skipping live golden FFI assertions");
        return;
    };

    let blank = std::fs::read(dir.join("memcard_blank.mcr")).expect("read memcard_blank.mcr");
    assert!(memcard_validate(&blank).expect("validate blank golden"));

    let mut rebuilt_blank = vec![0u8; MEMCARD_SIZE];
    memcard_format_blank(&mut rebuilt_blank).expect("format blank");
    assert_eq!(rebuilt_blank, blank);

    let one_slot =
        std::fs::read(dir.join("memcard_one_slot.mcr")).expect("read memcard_one_slot.mcr");
    assert!(memcard_validate(&one_slot).expect("validate one-slot golden"));
    let slot_info = memcard_read_slot(&one_slot, 1, None).expect("read golden slot 1");
    assert_eq!(slot_info.occupied, 1);
    assert_eq!(slot_info.filename_str(), "BASLUS-00422TEST");

    let mut rebuilt_one_slot = blank.clone();
    memcard_write_slot(&mut rebuilt_one_slot, 1, "BASLUS-00422TEST", None)
        .expect("write synthetic slot");
    assert_eq!(rebuilt_one_slot, one_slot);

    let emi_bytes = std::fs::read(dir.join("synthetic.emi")).expect("read synthetic.emi");
    let emi = emi_inspect(&emi_bytes).expect("inspect emi");
    assert_eq!(emi.magic_str(), "MATH_TBL");
    assert_eq!(emi.entry_count, 2);
    assert_eq!(emi.sector_size, 0x800);
    let e0 = emi_entry_info(&emi_bytes, 0).expect("emi entry 0");
    let e1 = emi_entry_info(&emi_bytes, 1).expect("emi entry 1");
    assert!(e0.size > 0);
    assert!(e1.offset >= e0.offset + u64::from(e0.size));

    let tim_bytes = std::fs::read(dir.join("synthetic.tim")).expect("read synthetic.tim");
    let tim = tim_inspect(&tim_bytes).expect("inspect tim");
    assert_eq!(tim.mode, TimMode::Indexed4 as u32);
    assert_eq!(tim.flags, 0x08);
    assert_eq!(tim.has_clut, 1);
    assert_eq!(tim.pixel_width, 16);
    assert_eq!(tim.pixel_height, 16);

    let vh_bytes = std::fs::read(dir.join("synthetic.vh")).expect("read synthetic.vh");
    let vb_bytes = std::fs::read(dir.join("synthetic.vb")).expect("read synthetic.vb");
    let vab = vab_inspect(&vh_bytes, &vb_bytes).expect("inspect vab");
    assert_eq!(vab.version, 7);
    assert_eq!(vab.program_blocks, 1);
    assert_eq!(vab.tone_count, 1);
    assert_eq!(vab.sample_count, 1);
    assert_eq!(vab.adpcm_frames, 2);
}
