// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The save edit's tables read the same from an extracted disc and from a disc image, both synthetic.

mod support;

use bof3_assets::coverage::source::{Directory, Disc};
use bof3_assets::tables::save_rules;
use bof3_emi::pack::{self, Payload};
use bof3_formats::characters::PAYLOAD_OFFSET;
use bof3_formats::game_tables::{LEVEL_GROWTH, PAYLOAD_START};
use bof3_formats::save::{LEVELS, RECORD_BYTES};
use std::fs;

const SECTOR: usize = 2048;

/// `GAME.EMI` with entry 0 holding one growth row and `START.EMI` with entry 8 holding Nina's starting level.
fn archives() -> [(&'static str, Vec<u8>); 2] {
    let mut game = vec![0u8; LEVEL_GROWTH.archive_offset - PAYLOAD_START + LEVEL_GROWTH.count * LEVEL_GROWTH.record];
    let row = LEVEL_GROWTH.archive_offset - PAYLOAD_START + (LEVELS + 2) * LEVEL_GROWTH.record;
    game[row..row + 8].copy_from_slice(&[0x2C, 0x01, 7, 3, 0x52, 0x14, 9, 0]);
    let mut start = vec![0u8; PAYLOAD_OFFSET + 8 * RECORD_BYTES];
    start[PAYLOAD_OFFSET + RECORD_BYTES + 6] = 4;
    let pack = |payloads: &[&[u8]]| pack::payloads(1, &payloads.iter().map(|bytes| Payload { bytes, file_type: 1, ram_ptr: 0 }).collect::<Vec<_>>()).expect("the archive packs");
    let empty: &[u8] = &[0; 4];
    [("GAME.EMI", pack(&[&game])), ("START.EMI", pack(&[empty, empty, empty, empty, empty, empty, empty, empty, &start]))]
}

/// An ISO 9660 directory record.
fn record(name: &[u8], extent: usize, size: usize, directory: bool) -> Vec<u8> {
    let mut r = vec![0u8; 33 + name.len() + usize::from(name.len().is_multiple_of(2))];
    r[0] = r.len() as u8;
    r[2..6].copy_from_slice(&(extent as u32).to_le_bytes());
    r[6..10].copy_from_slice(&(extent as u32).to_be_bytes());
    r[10..14].copy_from_slice(&(size as u32).to_le_bytes());
    r[14..18].copy_from_slice(&(size as u32).to_be_bytes());
    r[25] = if directory { 2 } else { 0 };
    r[32] = name.len() as u8;
    r[33..33 + name.len()].copy_from_slice(name);
    r
}

/// A cooked image holding `BIN/ETC/` and the archives: PVD at 16, the three directories at 17..20, files after.
fn image(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut image = vec![0u8; 20 * SECTOR];
    let mut etc = [record(&[0], 19, SECTOR, true), record(&[1], 18, SECTOR, true)].concat();
    for (name, bytes) in files {
        etc.extend(record(format!("{name};1").as_bytes(), image.len() / SECTOR, bytes.len(), false));
        image.extend(bytes);
        image.resize(image.len().next_multiple_of(SECTOR), 0);
    }
    let directories = [
        (17, [record(&[0], 17, SECTOR, true), record(&[1], 17, SECTOR, true), record(b"BIN", 18, SECTOR, true)].concat()),
        (18, [record(&[0], 18, SECTOR, true), record(&[1], 17, SECTOR, true), record(b"ETC", 19, SECTOR, true)].concat()),
        (19, etc),
    ];
    for (sector, bytes) in directories {
        image[sector * SECTOR..][..bytes.len()].copy_from_slice(&bytes);
    }
    image[16 * SECTOR..][..7].copy_from_slice(b"\x01CD001\x01");
    let root = record(&[0], 17, SECTOR, true);
    image[16 * SECTOR + 156..][..root.len()].copy_from_slice(&root);
    image
}

#[test]
fn the_save_tables_read_the_same_from_a_folder_and_an_image() {
    let out = support::scratch_dir("save_tables_from_folder_and_image");
    let files = archives();
    fs::create_dir_all(out.join("disc/BIN/ETC")).expect("the folder");
    for (name, bytes) in &files {
        support::write(&out.join("disc/BIN/ETC"), name, bytes);
    }
    support::write(&out, "disc.iso", image(&files));

    for rules in [save_rules(&Directory(&out.join("disc"))).expect("the folder reads"), save_rules(&Disc::open(&out.join("disc.iso")).expect("the image opens")).expect("the image reads")] {
        let row = rules.growth[LEVELS + 2];
        assert_eq!((row.exp, row.gains, row.abilities), (300, [7, 3, 5, 2, 1, 4], [9, 0]));
        assert_eq!((rules.new_game.len(), rules.new_game[1][6]), (8, 4));
    }
}
