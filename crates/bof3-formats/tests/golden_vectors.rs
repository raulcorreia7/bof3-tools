// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Validates the shared synthetic golden fixtures against `manifest.json` when `BOF3_GOLDEN_DIR`
//! is set; skips cleanly otherwise.

use std::fs;
use std::path::PathBuf;

use bof3_emi::emi::{Archive, MAGIC, SECTOR_SIZE};
use psx_formats::gfx::tim::{File as TimFile, Mode as TimMode};
use psx_formats::vab::Bank as VabBank;
use serde_json::Value;

fn golden_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("BOF3_GOLDEN_DIR")?;
    if dir.is_empty() {
        return None;
    }
    Some(PathBuf::from(dir))
}

fn assert_emi_manifest(dir: &std::path::Path, emi_spec: &Value) {
    let emi_bytes = fs::read(dir.join("synthetic.emi")).unwrap();
    assert_eq!(std::str::from_utf8(MAGIC).unwrap(), emi_spec["magic"].as_str().unwrap());
    assert_eq!(SECTOR_SIZE, emi_spec["sector_size"].as_u64().unwrap());
    let archive = Archive::parse(&emi_bytes).expect("parse synthetic.emi");
    assert_eq!(u64::from(archive.version()), emi_spec["version"].as_u64().unwrap());
    let expected_entries = emi_spec["entries"].as_array().expect("manifest.emi.entries");
    assert_eq!(archive.entries().len(), expected_entries.len());
    assert_eq!(archive.entries().len(), emi_spec["entry_count"].as_u64().unwrap() as usize);
    for (idx, expected) in expected_entries.iter().enumerate() {
        let entry = &archive.entries()[idx];
        assert_eq!(u64::from(entry.file_type), expected["file_type"].as_u64().unwrap());
        assert_eq!(u64::from(entry.ram_ptr), expected["ram_ptr"].as_u64().unwrap());
        assert_eq!(u64::from(entry.size), expected["size"].as_u64().unwrap());
    }
}

fn assert_tim_manifest(dir: &std::path::Path, tim_spec: &Value) {
    let tim_bytes = fs::read(dir.join("synthetic.tim")).unwrap();
    let flags = u32::from_le_bytes(tim_bytes[4..8].try_into().unwrap());
    assert_eq!(u64::from(flags), tim_spec["flags"].as_u64().unwrap());
    let tim = TimFile::read(&tim_bytes).expect("read synthetic.tim");
    assert_eq!(tim.mode, TimMode::Four);
    assert_eq!(tim_spec["mode"].as_str().unwrap(), "indexed4");
    let clut = tim.clut.as_ref().expect("synthetic.tim has CLUT");
    assert_eq!(u64::from(clut.width), tim_spec["clut_width_words"].as_u64().unwrap());
    assert_eq!(u64::from(clut.height), tim_spec["clut_height"].as_u64().unwrap());
    assert_eq!(u64::from(tim.image.width), tim_spec["image_width_words"].as_u64().unwrap());
    assert_eq!(u64::from(tim.image.height), tim_spec["image_height"].as_u64().unwrap());
    assert_eq!(tim.write(), tim_bytes, "synthetic.tim round-trip must be byte-exact");
}

fn assert_vab_manifest(dir: &std::path::Path, vab_spec: &Value) {
    let vh_bytes = fs::read(dir.join("synthetic.vh")).unwrap();
    let vb_bytes = fs::read(dir.join("synthetic.vb")).unwrap();
    assert_eq!(vh_bytes.len(), vab_spec["header_bytes"].as_u64().unwrap() as usize);
    assert_eq!(vb_bytes.len(), vab_spec["body_bytes"].as_u64().unwrap() as usize);
    let bank = VabBank::parse(&vh_bytes, &vb_bytes).expect("parse synthetic.vh/vb");
    assert_eq!(u64::from(bank.version), vab_spec["version"].as_u64().unwrap());
    assert_eq!(u64::from(bank.program_count), vab_spec["program_blocks"].as_u64().unwrap());
    assert_eq!(u64::from(bank.tone_count), vab_spec["tone_count"].as_u64().unwrap());
    assert_eq!(u64::from(bank.vag_count), vab_spec["sample_count"].as_u64().unwrap());
    assert_eq!(bank.encode_header(), vh_bytes, "synthetic.vh round-trip must be byte-exact");
}

#[test]
fn golden_vectors_match_manifest() {
    let Some(dir) = golden_dir() else {
        eprintln!("skipping golden vector checks: BOF3_GOLDEN_DIR is unset");
        return;
    };

    let manifest_text = fs::read_to_string(dir.join("manifest.json")).expect("read manifest.json");
    let manifest: Value = serde_json::from_str(&manifest_text).expect("parse manifest.json");
    let files = manifest["files"].as_object().expect("manifest.files object");

    for name in ["synthetic.emi", "synthetic.tim", "synthetic.vh", "synthetic.vb"] {
        let bytes = fs::read(dir.join(name)).unwrap_or_else(|e| panic!("read {name}: {e}"));
        let expected_len = files[name]["bytes"].as_u64().expect("file bytes length") as usize;
        assert_eq!(bytes.len(), expected_len, "{name} byte length");
    }

    assert_emi_manifest(&dir, &manifest["emi"]);
    assert_tim_manifest(&dir, &manifest["tim"]);
    assert_vab_manifest(&dir, &manifest["vab"]);
}
