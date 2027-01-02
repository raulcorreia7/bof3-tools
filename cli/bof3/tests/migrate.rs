// SPDX-License-Identifier: MIT
//! Integration tests for `bof3 migrate` (schema v1 to v2 `.zip` and `dev/`, with legacy `.pk4` input support).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::Compression;
use flate2::write::DeflateEncoder;

const BIN: &str = env!("CARGO_BIN_EXE_bof3");

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("bof3_migrate_test_{label}_{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn write_test_zip(path: &Path, entries: &[(&str, &[u8])], deflate: bool) {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let method: u16 = if deflate { 8 } else { 0 };

    for &(name, data) in entries {
        let compressed = if deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(data).expect("deflate write");
            enc.finish().expect("deflate finish")
        } else {
            data.to_vec()
        };
        let sum = crc32(data);
        let offset = out.len() as u32;
        let name_bytes = name.as_bytes();

        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0x1234u16.to_le_bytes()); // intentionally non-epoch
        out.extend_from_slice(&0x5678u16.to_le_bytes());
        out.extend_from_slice(&sum.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0x1234u16.to_le_bytes());
        central.extend_from_slice(&0x5678u16.to_le_bytes());
        central.extend_from_slice(&sum.to_le_bytes());
        central.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_size = central.len() as u32;
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    File::create(path).expect("create zip").write_all(&out).expect("write zip");
}

fn read_stored_entries(path: &Path) -> BTreeMap<String, (Vec<u8>, u16, u16)> {
    let data = fs::read(path).expect("read zip");
    let mut pos = 0usize;
    let mut out = BTreeMap::new();
    while pos + 4 <= data.len() {
        let sig = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        if sig != 0x0403_4B50 {
            break;
        }
        let time = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let date = u16::from_le_bytes([data[pos + 12], data[pos + 13]]);
        let len = u32::from_le_bytes([data[pos + 22], data[pos + 23], data[pos + 24], data[pos + 25]]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name = String::from_utf8(data[pos + 30..pos + 30 + name_len].to_vec()).expect("utf8");
        let start = pos + 30 + name_len + extra_len;
        let payload = data[start..start + len].to_vec();
        out.insert(name, (payload, time, date));
        pos = start + len;
    }
    out
}

fn make_minimal_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&0u32.to_be_bytes()); // dummy CRC for header-only test fixture
    out
}

#[test]
fn migrates_stored_and_deflated_v1_pk4_deterministically() {
    let tmp = TempDir::new("v1_pk4");
    let manifest = b"schema = 1\nid = \"sample\"\nname = \"Sample Pack\"\nversion = \"1.2.3\"\nauthor = \"Alice\"\ndependencies = [\"core-lib\"]\ntextures = true\n";
    let asset = b"hello world hello world hello world";
    let stored_in = tmp.path().join("stored.pk4");
    let deflated_in = tmp.path().join("deflated.pk4");
    write_test_zip(&stored_in, &[("textures/a.bin", asset), ("mod.toml", manifest)], false);
    write_test_zip(&deflated_in, &[("textures/a.bin", asset), ("mod.toml", manifest)], true);

    let out_a = tmp.path().join("out_a.zip");
    let out_b = tmp.path().join("out_b.zip");
    let run_a = Command::new(BIN).args(["migrate", stored_in.to_str().unwrap(), "--output", out_a.to_str().unwrap()]).output().expect("run migrate a");
    let run_b = Command::new(BIN).args(["migrate", deflated_in.to_str().unwrap(), "--output", out_b.to_str().unwrap()]).output().expect("run migrate b");
    assert!(run_a.status.success(), "{}", String::from_utf8_lossy(&run_a.stderr));
    assert!(run_b.status.success(), "{}", String::from_utf8_lossy(&run_b.stderr));

    let bytes_a = fs::read(&out_a).expect("read out_a");
    let bytes_b = fs::read(&out_b).expect("read out_b");
    assert_eq!(bytes_a, bytes_b, "stored and deflated v1 inputs must yield identical v2 .zip");
    let stdout_a = String::from_utf8_lossy(&run_a.stdout);
    assert!(stdout_a.contains("format=zip"));
    assert!(stdout_a.contains("schema=1->2"));
    assert!(stdout_a.contains("sha256="));

    let entries = read_stored_entries(&out_a);
    assert!(!entries.contains_key("mod.toml"));
    let (pack_toml, time, date) = entries.get("pack.toml").expect("pack.toml");
    assert_eq!((*time, *date), (0x0000, 0x0021));
    let pack_str = std::str::from_utf8(pack_toml).expect("utf8");
    assert!(pack_str.contains("schema = 2"));
    assert!(pack_str.contains("id = \"sample\""));
    assert!(pack_str.contains("version = \"1.2.3\""));
    assert!(pack_str.contains("dependencies = [\"core-lib\"]"));
    assert!(pack_str.contains("author = \"Alice\""));
    assert_eq!(entries.get("textures/a.bin").expect("asset").0, asset);
}

#[test]
fn migrates_loose_folder_generates_luau_and_sprite_stubs_for_dev_and_pk4() {
    let tmp = TempDir::new("loose");
    let src = tmp.path().join("my-pack");
    fs::create_dir_all(src.join("data")).expect("mkdir data");
    fs::create_dir_all(src.join("sprites")).expect("mkdir sprites");
    fs::write(src.join("data/items.toml"), "max_stack = 99\nlabel = \"Potion\"\n").expect("write items.toml");
    fs::write(src.join("sprites/hero.png"), make_minimal_png(64, 48)).expect("write hero.png");

    let dev_out = tmp.path().join("dev_out");
    let res_dev = Command::new(BIN).args(["migrate", src.to_str().unwrap(), "--output", dev_out.to_str().unwrap(), "--format", "dev"]).output().expect("run dev migrate");
    assert!(res_dev.status.success(), "{}", String::from_utf8_lossy(&res_dev.stderr));
    let pack_toml = fs::read_to_string(dev_out.join("pack.toml")).expect("read pack.toml");
    assert!(pack_toml.contains("schema = 2"));
    assert!(pack_toml.contains("id = \"my-pack\""));

    let luau = fs::read_to_string(dev_out.join("data.luau")).expect("read data.luau");
    assert!(luau.starts_with("--!strict\n"));
    assert!(luau.contains("[\"data/items.toml\"]"));
    assert!(luau.contains("max_stack = 99"));
    assert!(luau.contains("label = \"Potion\""));

    let sprite_stub: serde_json::Value = serde_json::from_str(&fs::read_to_string(dev_out.join("sprites/hero.sprite.json")).expect("read sprite stub")).expect("parse sprite stub");
    assert_eq!(sprite_stub["sheet"], "sprites/hero.png");
    assert_eq!(sprite_stub["cell_width"], 64);
    assert_eq!(sprite_stub["cell_height"], 48);

    let zip_out = tmp.path().join("dev_out.zip");
    let res_zip = Command::new(BIN).args(["migrate", src.to_str().unwrap(), "--output", zip_out.to_str().unwrap(), "--format", "zip"]).output().expect("run zip migrate");
    assert!(res_zip.status.success(), "{}", String::from_utf8_lossy(&res_zip.stderr));
    let zip_entries = read_stored_entries(&zip_out);
    assert!(zip_entries.contains_key("pack.toml"));
    assert!(zip_entries.contains_key("data.luau"));
    assert!(zip_entries.contains_key("sprites/hero.sprite.json"));

    let alias_out = tmp.path().join("dev_out_alias.zip");
    let res_alias = Command::new(BIN).args(["migrate", src.to_str().unwrap(), "--output", alias_out.to_str().unwrap(), "--format", "pk4"]).output().expect("run pk4 alias migrate");
    assert!(res_alias.status.success(), "{}", String::from_utf8_lossy(&res_alias.stderr));
    assert_eq!(fs::read(&zip_out).expect("read zip"), fs::read(&alias_out).expect("read alias zip"));
}

#[test]
fn check_and_diff_do_not_write_and_reject_invalid_inputs() {
    let tmp = TempDir::new("check_diff");
    let good = tmp.path().join("good.pk4");
    write_test_zip(&good, &[("mod.toml", b"schema = 1\nid = \"good\"\nname = \"Good\"\nversion = \"1.0.0\"\n")], false);
    let unused_out = tmp.path().join("should_not_exist.pk4");

    let check = Command::new(BIN).args(["migrate", good.to_str().unwrap(), "--check"]).output().expect("run check");
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    assert!(String::from_utf8_lossy(&check.stdout).contains("ok:"));

    let diff = Command::new(BIN).args(["migrate", good.to_str().unwrap(), "--output", unused_out.to_str().unwrap(), "--diff"]).output().expect("run diff");
    assert!(diff.status.success(), "{}", String::from_utf8_lossy(&diff.stderr));
    let diff_out = String::from_utf8_lossy(&diff.stdout);
    assert!(diff_out.contains("dry-run:"));
    assert!(diff_out.contains("pack.toml"));
    assert!(diff_out.contains("mod.toml"));
    assert!(!unused_out.exists());

    let bad_schema = tmp.path().join("bad_schema.pk4");
    write_test_zip(&bad_schema, &[("pack.toml", b"schema = 99\nid = \"bad\"\n")], false);
    let bad_schema_res = Command::new(BIN).args(["migrate", bad_schema.to_str().unwrap(), "--check"]).output().expect("run bad schema");
    assert!(!bad_schema_res.status.success());

    let forbidden = tmp.path().join("forbidden.pk4");
    write_test_zip(&forbidden, &[("mod.toml", b"schema = 1\nid = \"movie\"\n"), ("media/movies/opening-60fps.mpg", b"nope")], false);
    let forbidden_res = Command::new(BIN).args(["migrate", forbidden.to_str().unwrap(), "--check"]).output().expect("run forbidden");
    assert!(!forbidden_res.status.success());

    let corrupt = tmp.path().join("corrupt.pk4");
    fs::write(&corrupt, b"PK\x03\x04truncated").expect("write corrupt");
    let corrupt_res = Command::new(BIN).args(["migrate", corrupt.to_str().unwrap(), "--check"]).output().expect("run corrupt");
    assert!(!corrupt_res.status.success());
}

#[test]
fn refuses_overwrite_without_in_place_and_allows_atomic_in_place() {
    let tmp = TempDir::new("in_place");
    let pk4 = tmp.path().join("pack.pk4");
    write_test_zip(&pk4, &[("mod.toml", b"schema = 1\nid = \"inplace\"\nname = \"In Place\"\nversion = \"1.0.0\"\n")], false);
    let refused = Command::new(BIN).args(["migrate", pk4.to_str().unwrap(), "--output", pk4.to_str().unwrap()]).output().expect("run refused");
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--in-place"));

    let ok_pk4 = Command::new(BIN).args(["migrate", pk4.to_str().unwrap(), "--in-place"]).output().expect("run in-place pk4");
    assert!(ok_pk4.status.success(), "{}", String::from_utf8_lossy(&ok_pk4.stderr));
    let entries = read_stored_entries(&pk4);
    assert!(entries.contains_key("pack.toml"));
    assert!(!entries.contains_key("mod.toml"));

    let dir = tmp.path().join("folder");
    fs::create_dir_all(&dir).expect("mkdir folder");
    fs::write(dir.join("mod.toml"), "schema = 1\nid = \"dirpack\"\nversion = \"2.0.0\"\n").expect("write mod.toml");
    let refused_dir = Command::new(BIN).args(["migrate", dir.to_str().unwrap(), "--output", dir.to_str().unwrap(), "--format", "dev"]).output().expect("run refused dir");
    assert!(!refused_dir.status.success());

    let ok_dir = Command::new(BIN).args(["migrate", dir.to_str().unwrap(), "--in-place"]).output().expect("run in-place dir");
    assert!(ok_dir.status.success(), "{}", String::from_utf8_lossy(&ok_dir.stderr));
    assert!(dir.join("pack.toml").exists());
    assert!(!dir.join("mod.toml").exists());
}
