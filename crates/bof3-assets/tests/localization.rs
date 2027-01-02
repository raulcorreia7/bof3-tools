// SPDX-License-Identifier: LicenseRef-MITNC-1.0
mod support;

use std::collections::BTreeMap;
use std::fs;

use bof3_assets::text::inventory::inventory;
use bof3_emi::pack::{self, Payload};

#[test]
fn shared_slots_count_once_and_operands_are_not_terminators() {
    let root = support::scratch_dir("inventory-slots");
    fs::create_dir(root.join("BIN")).unwrap();
    assert!(inventory(&root).is_err());
    let payload = Payload { bytes: b"\x06\0\x06\0\x0f\0Sample\x07\0\0", file_type: 0, ram_ptr: 0x8001_0000 };
    let archive = pack::payloads(1, &[payload]).unwrap();
    for file in ["B.EMI", "A.EMI"] {
        fs::write(root.join("BIN").join(file), &archive).unwrap();
    }
    let report = inventory(&root).unwrap();
    assert!(!report.revision_verified);
    let json = serde_json::to_string(&report).unwrap();
    assert_eq!(json, serde_json::to_string(&inventory(&root).unwrap()).unwrap());
    assert!(!json.contains("Sample"));
    assert_eq!(report.tables.len(), 2);
    let first = &report.tables[0];
    assert_eq!((&*first.archive, first.entry, first.family, first.encoding), ("BIN/A.EMI", 0, "dialogue", "message"));
    assert_eq!(first.records, 1);
    assert_eq!(first.controls, BTreeMap::from([("END".into(), 1), ("VAR:00".into(), 1)]));
}

#[test]
fn bad_resource_offsets_name_the_entry() {
    let root = support::scratch_dir("inventory-offsets");
    fs::create_dir(root.join("BIN")).unwrap();
    let payload = Payload { bytes: &[8, 0, 0, 0, 100, 0, 0, 0], file_type: 0, ram_ptr: 0x8001_a000 };
    fs::write(root.join("BIN/X.EMI"), pack::payloads(1, &[payload]).unwrap()).unwrap();
    let error = inventory(&root).err().unwrap().to_string();
    assert!(error.contains("BIN/X.EMI: entry 0"), "{error}");
}

#[test]
fn retail_families_and_artwork_have_distinct_sources() {
    let Some(root) = support::retail_disc() else { return };
    let report = inventory(&root).unwrap();
    assert_eq!(report.tables.iter().map(|row| row.records).sum::<usize>(), 40830);
    assert!(report.tables.iter().any(|row| row.controls.keys().any(|tag| tag.starts_with("RAW:"))));
    for row in report.tables.iter().filter(|row| matches!(row.family, "items" | "abilities")) {
        assert!(row.controls["END"] <= row.records);
        assert!(row.padding_bytes > 0);
    }
    let mut families = BTreeMap::new();
    for table in report.tables {
        *families.entry(table.family).or_insert(0) += table.records;
    }
    eprintln!("{} archives, {} sheets, {families:?}", report.archives, report.textures.len());
    assert_eq!(report.archives, 880);
    assert_eq!(families["dialogue"], 11336);
    assert_eq!(families["genes"], 44 * 18);
    assert_eq!(report.textures.len(), 14);
    for family in
        ["dialogue", "credits", "shop", "menu", "battle", "items", "characters", "abilities", "enemies", "descriptions", "system", "masters", "save-title", "genes", "gene-descriptions", "minigame"]
    {
        assert!(families[family] > 0);
    }
    assert!(report.textures.iter().any(|sheet| sheet.archive == "BIN/ETC/START.EMI" && sheet.entry == 5 && sheet.sheet == "title-options"));
    assert!(report.textures.iter().any(|sheet| sheet.archive == "BIN/ETC/STATUS.EMI" && sheet.entry == 1 && sheet.sheet == "status-labels"));
}

#[test]
fn unknown_commands_and_zero_operands_survive_the_codec() {
    use bof3_formats::text::tokens::{Form, Token};
    let bytes = [0x1d, 15, 0, 7, 0, 0];
    let tokens = Form::Dialogue.validate(&bytes).unwrap();
    assert_eq!(tokens, [Token::Unknown(0x1d), Token::Style(0), Token::Control("VAR:00".into()), Token::Control("END".into())]);
    assert_eq!(Form::Dialogue.encode(&tokens).unwrap(), bytes);
    assert!(Form::Dialogue.validate(&[b'A', 22, 0x20]).is_ok());
    for (name, padding) in [(b"AB".as_slice(), 0), (b"A\0", 0), (b"A\0\0\0", 2), (b"A\x05\0\0\0", 1)] {
        assert_eq!(Form::Name.padding(&Form::Name.validate(name).unwrap()), padding);
    }
    assert!(Form::SaveTitle.validate(&[0x82, 0x60, b'%', b's', 0]).is_ok());
}

#[test]
fn incomplete_records_fail_with_their_source() {
    use bof3_assets::text::inventory::{Source, verify};
    use bof3_formats::text::tokens::Form;
    struct Memory;
    impl Source for Memory {
        fn archives(&self) -> bof3_assets::Result<Vec<String>> {
            Ok(vec!["BIN/X.EMI".into()])
        }
        fn read(&self, _: &str) -> bof3_assets::Result<Vec<u8>> {
            let item = Payload { bytes: b"\x02\0Abc\x07\0", file_type: 0, ram_ptr: 0x8001_0000 };
            Ok(pack::payloads(1, &[item]).unwrap())
        }
    }
    let error = verify(&Memory).err().unwrap().to_string();
    assert!(error.contains("BIN/X.EMI: entry 0 dialogue at 0x2") && error.contains("unterminated"), "{error}");
    for bytes in [b"".as_slice(), b"A", b"A\x0f", b"A\x07", b"A\x16"] {
        assert!(Form::Dialogue.decode(bytes).is_err());
    }
    assert!(Form::Ascii.decode(b"AB").is_err());
    assert!(Form::SaveTitle.decode(&[0x82, 0]).is_err());
    assert!(Form::Message.decode(&[b'A', 2]).is_err());
}
