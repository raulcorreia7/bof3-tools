// SPDX-License-Identifier: MIT
mod support;

use psx_cd::{Image, rebuild};
use sha2::{Digest, Sha256};
use std::fs;

fn fixture_input(root: &std::path::Path) {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebuild");
    fs::create_dir_all(root).unwrap();
    for name in ["ALPHA.TXT", "ZETA.BIN"] {
        fs::copy(fixture.join(name), root.join(name)).unwrap();
    }
}

#[test]
fn rebuilds_sorted_top_level_files_to_a_byte_stable_cooked_iso() {
    let dir = support::out_dir("rebuilds_sorted_top_level_files_to_a_byte_stable_cooked_iso");
    let root = dir;
    let input = root.join("input");
    fixture_input(&input);
    let first = root.join("first.iso");
    let second = root.join("second.iso");
    let labels = rebuild::VolumeLabels { system: "FIXTURE-SYSTEM", volume: "FIXTURE VOLUME" };

    rebuild::iso_with_labels(&input, &first, labels).unwrap();
    rebuild::iso_with_labels(&input, &second, labels).unwrap();

    let first_bytes = fs::read(&first).unwrap();
    assert_eq!(first_bytes, fs::read(&second).unwrap());
    assert_eq!(first_bytes.len(), 21 * 2_048);
    assert_eq!(Sha256::digest(&first_bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>(), "1997bdd3837a50f473ae727e7f8d1bdcbe7a1cafbead8a4e351c707e62a6c59c");

    let mut image = Image::open(&first).unwrap();
    let entries = image.entries().unwrap();
    assert_eq!(
        entries.iter().filter(|entry| !entry.is_directory).map(|entry| (entry.path.clone(), entry.lba, entry.size)).collect::<Vec<_>>(),
        vec![("ALPHA.TXT".into(), 19, 6), ("ZETA.BIN".into(), 20, 3),]
    );
    Image::open(&first).unwrap().extract(root.join("out")).unwrap();
    assert_eq!(fs::read(root.join("out/ALPHA.TXT")).unwrap(), b"hello\n");
    assert_eq!(fs::read(root.join("out/ZETA.BIN")).unwrap(), [0, 1, 255]);
}

#[test]
fn two_track_checks_each_span_before_writing() {
    use psx_cd::inventory::{Owner, Span, TwoTrackInventory};

    let dir = support::out_dir("two_track_checks_each_span_before_writing");
    let cue = dir.join("fixture.cue");
    let sheet = b"FILE data.bin BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00\nFILE audio.bin BINARY\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";
    let data = support::fixture(true, false);
    let audio = [7; psx_cd::RAW_SECTOR_SIZE as usize];
    fs::write(&cue, sheet).unwrap();
    fs::write(dir.join("data.bin"), &data).unwrap();
    fs::write(dir.join("audio.bin"), audio).unwrap();
    let inventory = TwoTrackInventory::read(&cue, &[]).unwrap();
    let provide = |span: &Span| {
        let bytes: &[u8] = match span.owner {
            Owner::Cue => sheet,
            Owner::Audio => &audio,
            _ => &data,
        };
        Ok(&bytes[span.bytes.start as usize..span.bytes.end as usize])
    };
    let (mut text, mut first, mut second) = (Vec::new(), Vec::new(), Vec::new());
    rebuild::two_track(&inventory, provide, &mut text, &mut first, &mut second).unwrap();
    assert_eq!(text, sheet);
    assert_eq!(first, data);
    assert_eq!(second, audio);

    let mut rejected = Vec::new();
    let damaged = |span: &Span| if span.owner == Owner::Audio { Ok(&[0; psx_cd::RAW_SECTOR_SIZE as usize][..]) } else { provide(span) };
    let error = rebuild::two_track(&inventory, damaged, &mut std::io::sink(), &mut std::io::sink(), &mut rejected).unwrap_err();
    assert!(error.to_string().contains("digest mismatch at audio byte 0"));
    assert!(rejected.is_empty());
}
