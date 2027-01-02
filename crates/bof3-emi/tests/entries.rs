// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The per-entry decoders, over a synthetic archive on disk.

mod support;

use bof3_emi::{TYPE_SEP, TYPE_VAB_BODY, TYPE_VAB_HEADER};
use std::fs;

use bof3_emi::entry::{palette, sep};
use bof3_emi::fixtures::archive_at;
use psx_formats::fixtures::{tiny_bank, tiny_sep};

/// A CLUT block of one 4bpp row.
fn bank() -> Vec<u8> {
    (0..16u16).flat_map(u16::to_le_bytes).collect()
}

/// An archive holding a VAB header and body, a SEP package and a palette.
fn archive_bytes() -> Vec<u8> {
    let (header, body) = tiny_bank();
    archive_at(&[(TYPE_VAB_HEADER, 0x8010_0000, &header), (TYPE_VAB_BODY, 0x8010_0000, &body), (TYPE_SEP, 0, &tiny_sep()), (0, 0x8003_3800, &bank())])
}

/// The archive on disk, and its path.
fn archive_on_disk(directory: &std::path::Path) -> std::path::PathBuf {
    let path = directory.join("fixture.EMI");
    fs::write(&path, archive_bytes()).unwrap();
    path
}

#[test]
fn the_entry_decoders_write_what_they_read() {
    let out = support::out_dir("the_entry_decoders_write_what_they_read");
    let fixtures = support::out_dir("the_entry_decoders_input");
    let path = archive_on_disk(fixtures.as_path());

    let palette = palette(&path, 3).unwrap();
    let json = palette.json();
    assert!(json.contains("\"format\": \"psx-clut\"") && json.contains("\"words\": 16") && json.contains("\"rows_4bpp\": 1"));
    assert_eq!(json.matches("\"index\"").count(), 16);
    support::write(&out, "palette.json", json);
    let strip = palette.png_strip();
    assert_eq!(&strip[..8], b"\x89PNG\r\n\x1a\n");
    support::write(&out, "palette-strip.png", strip);

    let package = sep(&path, 2).unwrap();
    assert_eq!(package.encode(), tiny_sep());
    support::write(&out, "sequence-package.bin", package.encode());
}
