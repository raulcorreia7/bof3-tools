// SPDX-License-Identifier: MIT
mod support;

use psx_cd::{Image, metadata};
use std::fs;
use std::io::Cursor;

fn assert_extracts_fixture(raw: bool, test: &str) {
    let dir = support::out_dir(test);
    let root = dir;
    let image_path = root.join(if raw { "fixture.bin" } else { "fixture.iso" });
    fs::write(&image_path, support::fixture(raw, false)).unwrap();
    let paths = Image::open(&image_path).unwrap().extract(root.join("out")).unwrap();
    assert_eq!(paths.len(), 2);
    assert_eq!(fs::read(root.join("out/HELLO.TXT")).unwrap(), b"hello");
    assert_eq!(fs::read(root.join("out/DIR/DATA.BIN")).unwrap(), [0, 1, 255]);
}

#[test]
fn extracts_cooked_iso_fixture_byte_exactly() {
    assert_extracts_fixture(false, "extracts_cooked_iso_fixture_byte_exactly");
}

#[test]
fn extracts_raw_mode2_fixture_byte_exactly() {
    let dir = support::out_dir("extracts_raw_mode2_fixture_byte_exactly");
    let root = dir;
    let image_path = root.join("fixture.bin");
    fs::write(&image_path, support::fixture(true, false)).unwrap();
    Image::open(&image_path).unwrap().extract(root.join("out")).unwrap();
    assert_eq!(fs::read(root.join("out/HELLO.TXT")).unwrap(), b"hello");
    assert_eq!(fs::metadata(root.join("out/license_data.dat")).unwrap().len(), 28_032);
}

#[test]
fn rejects_iso_file_units_and_interleave_gaps() {
    // DATA.BIN;1 follows the two 34-byte directory records in sector 22.
    let at = 22 * 2048 + 2 * 34;
    for (unit, gap) in [(1, 0), (0, 1), (1, 1)] {
        let mut bytes = support::fixture(false, false);
        bytes[at + 26..at + 28].copy_from_slice(&[unit, gap]);
        let mut image = Image::from_reader(Cursor::new(bytes)).unwrap();
        assert!(image.entries().unwrap_err().to_string().contains("interleav"));
    }
}

#[test]
fn rejects_missing_padding_after_even_identifier() {
    let mut bytes = support::fixture(false, false);
    let at = 22 * 2048 + 2 * 34;
    bytes[at] -= 1; // End the record immediately after DATA.BIN;1.
    let mut image = Image::from_reader(Cursor::new(bytes)).unwrap();
    assert!(image.entries().unwrap_err().to_string().contains("truncated"));
}

#[test]
fn lba_table_counts_every_xa_sector() {
    let dir = support::out_dir("lba_table_counts_every_xa_sector");
    let output = dir.join("disc_lba.json");
    let entries = Image::from_reader(Cursor::new(support::xa_fixture())).unwrap().entries().unwrap();
    metadata::write_lba_json_with(&output, &entries, &dir, &dir, metadata::ArchiveNaming::default()).unwrap();

    let table: serde_json::Value = serde_json::from_slice(&fs::read(output).unwrap()).unwrap();
    let rows = table["entries"].as_array().unwrap();
    let stream = rows.iter().find(|row| row["name"] == "STREAM.XA").unwrap();
    assert_eq!(stream["length"], support::XA_SECTORS);
    assert_eq!(stream["bytes"], 20_480);
}

#[test]
fn two_track_inventory() {
    use psx_cd::RAW_SECTOR_SIZE;
    use psx_cd::inventory::{Owner, TwoTrackInventory};
    use std::path::Path;

    let dir = support::out_dir("two_track_inventory");
    let cue = dir.join("fixture.cue");
    let sheet = "FILE \"data.bin\" BINARY\r\n TRACK 01 MODE2/2352\r\n INDEX 01 00:00:00\r\nFILE \"audio.bin\" BINARY\r\n TRACK 02 AUDIO\r\n INDEX 00 00:00:00\r\n INDEX 01 00:00:01\r\n";
    fs::write(&cue, sheet).unwrap();
    let mut data = support::fixture(true, false);
    let unused = 19 * RAW_SECTOR_SIZE + 24;
    data[unused as usize] = 0x7d;
    fs::write(dir.join("data.bin"), &data).unwrap();
    let mut audio = vec![0x34; 3 * RAW_SECTOR_SIZE as usize];
    audio[..RAW_SECTOR_SIZE as usize].fill(0x56);
    fs::write(dir.join("audio.bin"), &audio).unwrap();

    let code = [(Path::new("DIR/DATA.BIN"), 1..3)];
    let inventory = TwoTrackInventory::read(&cue, &code).unwrap();
    assert_eq!(inventory, TwoTrackInventory::read(&cue, &code).unwrap());
    inventory.validate(&cue, &code).unwrap();
    assert_eq!(inventory.cue.bytes, 0..sheet.len() as u64);
    assert_eq!(inventory.cue.sha256, psx_cd::checksum::sha256_hex(sheet.as_bytes()));
    assert_eq!(inventory.data[0].owner, Owner::Sector);
    assert!(inventory.data.iter().any(|s| s.owner == Owner::File("HELLO.TXT".into(), 0) && s.bytes == (21 * RAW_SECTOR_SIZE + 24..21 * RAW_SECTOR_SIZE + 29)));
    for (spans, source) in [(&inventory.data, data), (&inventory.audio, audio)] {
        let mut cursor = 0;
        for span in spans {
            assert_eq!(span.bytes.start, cursor);
            cursor = span.bytes.end;
            assert_eq!(span.sha256, psx_cd::checksum::sha256_hex(&source[span.bytes.start as usize..cursor as usize]));
        }
        assert_eq!(cursor, source.len() as u64);
    }
    assert_eq!(inventory.audio[0].owner, Owner::Pregap);
    assert_eq!(inventory.audio[0].bytes, 0..RAW_SECTOR_SIZE);
    assert_eq!(inventory.audio[1].owner, Owner::Audio);
    assert!(inventory.data.iter().any(|s| s.owner == Owner::Residue && s.bytes.contains(&unused)));
    let start = 23 * RAW_SECTOR_SIZE + 25;
    let index = inventory.data.iter().position(|s| s.bytes.start == start).unwrap();
    assert_eq!(inventory.data[index].bytes, start..start + 2);
    assert_eq!(inventory.data[index].owner, Owner::Regenerate("DIR/DATA.BIN".into(), 1));
    assert!(TwoTrackInventory::read(&cue, &[(code[0].0, 0..2), (code[0].0, 1..3)]).is_err());
    assert!(TwoTrackInventory::read(&cue, &[(code[0].0, 2..4)]).is_err());
    let check_rejection = |changed: TwoTrackInventory, offset| {
        let error = changed.validate(&cue, &code).unwrap_err();
        assert!(error.to_string().contains(&format!("data byte {offset}")), "{error}");
    };
    let mut gap = inventory.clone();
    gap.data.remove(index);
    check_rejection(gap, start);
    let mut overlap = inventory.clone();
    overlap.data[index].bytes.start -= 1;
    check_rejection(overlap, start - 1);
    let mut relabeled = inventory.clone();
    relabeled.data[index].owner = Owner::Residue;
    check_rejection(relabeled, start);

    let mut modified = support::fixture(true, false);
    modified[unused as usize] = 0x7e;
    fs::write(dir.join("data.bin"), modified).unwrap();
    check_rejection(inventory, unused);
}

#[test]
fn inventory_counts_xa_bytes_but_no_synthetic_pregap_bytes() {
    use psx_cd::inventory::{Owner, TwoTrackInventory};
    use psx_cd::{RAW_SECTOR_SIZE, XA_SECTOR_SIZE};

    let dir = support::out_dir("inventory_counts_xa_bytes");
    let cue = dir.join("fixture.cue");
    let text = "FILE data.bin BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00\nFILE audio.bin BINARY\nTRACK 02 AUDIO\nPREGAP 00:02:00\nINDEX 01 00:00:00\n";
    fs::write(&cue, text).unwrap();
    fs::write(dir.join("data.bin"), support::xa_fixture()).unwrap();
    fs::write(dir.join("audio.bin"), [7; RAW_SECTOR_SIZE as usize]).unwrap();
    let inventory = TwoTrackInventory::read(&cue, &[]).unwrap();
    assert_eq!(inventory.audio.len(), 1);
    assert_eq!(inventory.audio[0].owner, Owner::Audio);
    let stream: Vec<_> = inventory.data.iter().filter(|s| matches!(&s.owner, Owner::File(path, _) if path == std::path::Path::new("STREAM.XA"))).collect();
    assert_eq!(stream.len(), support::XA_SECTORS);
    for (index, span) in stream.iter().enumerate() {
        let start = (24 + index as u64) * RAW_SECTOR_SIZE + 16;
        assert_eq!(span.bytes, start..start + XA_SECTOR_SIZE as u64);
        assert_eq!(span.owner, Owner::File("STREAM.XA".into(), (index * XA_SECTOR_SIZE) as u64));
    }
    fs::write(&cue, text.replace("00:02:00", "00:01:00")).unwrap();
    assert!(inventory.validate(&cue, &[]).unwrap_err().to_string().contains("CUE byte 0"));
}
